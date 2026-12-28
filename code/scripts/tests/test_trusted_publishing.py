"""Tests for the OIDC exchanges and uploads. No network: fakes are injected."""

from __future__ import annotations

import base64
import email.parser
import hashlib
import io
import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

import publish_crates as crates
import publish_pypi as pypi
import trusted_publishing as tp

BEARER = "runner-request-token"
JWT = "oidc.jwt.value"
TOKEN = "registry-upload-token"
ENV = {
    "ACTIONS_ID_TOKEN_REQUEST_URL": "https://oidc.example/token?api=2",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN": BEARER,
    "GITHUB_TOKEN": "gh-token",
    "GITHUB_ACTIONS": "true",
    "PATH": "/usr/bin",
}


class FakeHttp:
    """Answers requests in order and records them."""

    def __init__(self, *responses: tuple[int, object]) -> None:
        self.responses = list(responses)
        self.requests: list[tuple[str, str, dict, bytes | None]] = []

    def __call__(self, method, url, headers, body):
        self.requests.append((method, url, dict(headers), body))
        status, payload = self.responses.pop(0)
        if not isinstance(payload, bytes):
            payload = json.dumps(payload).encode()
        return status, payload


OIDC = (200, {"value": JWT})
MINTED = (200, {"token": TOKEN})


class OidcTests(unittest.TestCase):
    def test_requests_the_audience_with_the_runner_bearer(self) -> None:
        http = FakeHttp(OIDC)
        self.assertEqual(tp.github_oidc_token("crates.io", ENV, http), JWT)
        method, url, headers, body = http.requests[0]
        self.assertEqual(
            (method, url, body),
            ("GET", "https://oidc.example/token?api=2&audience=crates.io", None),
        )
        self.assertEqual(headers["Authorization"], f"Bearer {BEARER}")

    def test_refuses_without_permission_or_over_plain_http(self) -> None:
        for env in ({}, ENV | {"ACTIONS_ID_TOKEN_REQUEST_URL": "http://x"}):
            http = FakeHttp()
            with self.assertRaises(tp.PublishError):
                tp.github_oidc_token("pypi", env, http)
            self.assertEqual(http.requests, [])

    def test_errors_carry_the_status_and_no_secret(self) -> None:
        echo = {"message": f"bad {BEARER}\n::set-output name=x::y", "raw": "leak"}
        for response in ((403, echo), (302, b"moved"), (200, b"<html>"), (200, [1])):
            with self.subTest(response=response):
                with self.assertRaises(tp.PublishError) as caught:
                    tp.github_oidc_token("pypi", ENV, FakeHttp(response))
                text = str(caught.exception)
                self.assertNotIn(BEARER, text)
                self.assertNotIn("leak", text)
                self.assertNotIn("\n", text)

    def test_a_success_without_a_usable_token_fails_closed(self) -> None:
        for payload in ({}, {"value": ""}, {"value": 1}, {"value": "a b"}, {"value": "a\n"}):
            with self.subTest(payload=payload), self.assertRaises(tp.PublishError):
                tp.github_oidc_token("pypi", ENV, FakeHttp((200, payload)))

    def test_a_malformed_header_is_not_quoted_back(self) -> None:
        # http.client refuses the value before connecting, naming it in full.
        headers = {"Authorization": "Bearer s3cret\nX: y"}
        with self.assertRaises(tp.PublishError) as caught:
            tp.urllib_http("GET", "http://127.0.0.1:9/", headers, None)
        self.assertNotIn("s3cret", str(caught.exception))

    def test_a_secret_across_the_cut_is_not_left_half_printed(self) -> None:
        text = "x" * 490 + BEARER
        for payload in ({"message": text}, {"errors": [{"detail": text}]}):
            with self.subTest(payload=list(payload)):
                with self.assertRaises(tp.PublishError) as caught:
                    tp.github_oidc_token("pypi", ENV, FakeHttp((403, payload)))
                self.assertIn("x" * 490 + "***", str(caught.exception))
                self.assertNotIn(BEARER[:6], str(caught.exception))

    def test_child_env_drops_the_runners_credentials(self) -> None:
        child = tp.child_env(ENV, {"X": "1"})
        self.assertEqual(child, {"GITHUB_ACTIONS": "true", "PATH": "/usr/bin", "X": "1"})


def wheel(dist: Path) -> Path:
    path = dist / "demo_pkg-1.0-py3-none-any.whl"
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(
            "demo_pkg-1.0.dist-info/METADATA",
            "Metadata-Version: 2.4\nName: demo_pkg\nVersion: 1.0\nSummary: Caf\u00e9\n"
            "Classifier: A\nClassifier: B\nRequires-Dist: x>=1\nLicense-File: LICENSE\n"
            "Project-URL: Home, https://example.org\n\n# Read me\n",
        )
    return path


def sdist(dist: Path) -> Path:
    path = dist / "demo_pkg-1.0.tar.gz"
    data = b"Metadata-Version: 2.4\nName: demo_pkg\nVersion: 1.0\n"
    with tarfile.open(path, "w:gz") as archive:
        info = tarfile.TarInfo("demo_pkg-1.0/PKG-INFO")
        info.size = len(data)
        archive.addfile(info, io.BytesIO(data))
    return path


class PyPiTests(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dist = Path(temp.name)
        self.sdist, self.wheel = sdist(self.dist), wheel(self.dist)
        self.lines: list[str] = []

    def test_the_form_carries_the_metadata_as_twine_would(self) -> None:
        fields = pypi.form_fields(self.wheel)
        for pair in (
            (":action", "file_upload"), ("protocol_version", "1"), ("name", "demo-pkg"),
            ("version", "1.0"), ("filetype", "bdist_wheel"), ("pyversion", "py3"),
            ("metadata_version", "2.4"), ("summary", "Caf\u00e9"), ("classifiers", "A"),
            ("classifiers", "B"), ("requires_dist", "x>=1"), ("license_file", "LICENSE"),
            ("project_urls", "Home, https://example.org"), ("description", "# Read me\n"),
            ("sha256_digest", hashlib.sha256(self.wheel.read_bytes()).hexdigest()),
        ):
            self.assertIn(pair, fields)
        source = dict(pypi.form_fields(self.sdist))
        self.assertEqual((source["filetype"], source["pyversion"]), ("sdist", "source"))

    def test_exchange_then_one_post_per_file(self) -> None:
        http = FakeHttp(OIDC, MINTED, (200, b""), (200, b""))
        pypi.publish(self.dist, ENV, http, self.lines.append)
        self.assertIn("audience=pypi", http.requests[0][1])
        method, url, _headers, body = http.requests[1]
        self.assertEqual((method, url), ("POST", "https://pypi.org/_/oidc/mint-token"))
        self.assertEqual(json.loads(body), {"token": JWT})
        for request, path in zip(http.requests[2:], (self.wheel, self.sdist), strict=True):
            method, url, headers, body = request
            self.assertEqual((method, url), ("POST", "https://upload.pypi.org/legacy/"))
            basic = base64.b64decode(headers["Authorization"].removeprefix("Basic "))
            self.assertEqual(basic, f"__token__:{TOKEN}".encode())
            boundary = headers["Content-Type"].split("boundary=")[1]
            message = email.parser.BytesParser().parsebytes(
                f"Content-Type: {headers['Content-Type']}\r\n\r\n".encode() + body
            )
            self.assertTrue(body.endswith(f"--{boundary}--\r\n".encode()))
            content = message.get_payload()[-1]
            self.assertEqual(content.get_filename(), path.name)
            self.assertEqual(content.get_payload(decode=True), path.read_bytes())
        # The only line naming the token asks the runner to mask it.
        self.assertEqual([line for line in self.lines if TOKEN in line], [f"::add-mask::{TOKEN}"])

    def test_a_refused_upload_stops_and_is_reported_scrubbed(self) -> None:
        http = FakeHttp(OIDC, MINTED, (400, f"File exists\n::warning::{TOKEN}".encode()))
        with self.assertRaisesRegex(tp.PublishError, "HTTP 400: File exists") as caught:
            pypi.publish(self.dist, ENV, http, self.lines.append)
        self.assertNotIn(TOKEN, str(caught.exception))
        self.assertNotIn("\n", str(caught.exception))
        self.assertEqual(len(http.requests), 3)

    def test_server_errors_are_retried_a_bounded_number_of_times(self) -> None:
        waits: list[float] = []
        ok = (200, b"")
        http = FakeHttp(OIDC, MINTED, (502, b""), (503, b""), ok, ok)
        pypi.publish(self.dist, ENV, http, self.lines.append, waits.append)
        self.assertEqual((len(http.requests), waits), (6, [5, 20]))
        http = FakeHttp(OIDC, MINTED, *[(500, b"down")] * 3)
        with self.assertRaisesRegex(tp.PublishError, "HTTP 500"):
            pypi.publish(self.dist, ENV, http, self.lines.append, waits.append)
        self.assertEqual(len(http.requests), 5)

    def test_a_long_upload_refusal_is_scrubbed_before_it_is_cut(self) -> None:
        body = ("y" * 490 + TOKEN).encode()
        waits: list[float] = []
        with self.assertRaises(tp.PublishError) as caught:
            pypi.publish(self.dist, ENV, FakeHttp(OIDC, MINTED, (400, body)),
                         self.lines.append, waits.append)
        self.assertNotIn(TOKEN[:6], str(caught.exception))
        self.assertEqual(waits, [])

    def test_the_file_part_is_typed_and_old_metadata_has_no_license_file(self) -> None:
        body = pypi.multipart([], "f.whl", b"w", "b0undary")
        self.assertIn(b'filename="f.whl"\r\nContent-Type: application/octet-stream\r\n', body)
        with zipfile.ZipFile(self.wheel, "w") as archive:
            archive.writestr(
                "demo_pkg-1.0.dist-info/METADATA",
                "Metadata-Version: 2.3\nName: demo_pkg\nVersion: 1.0\nLicense-File: L\n",
            )
        self.assertNotIn("license_file", dict(pypi.form_fields(self.wheel)))

    def test_a_refused_exchange_uploads_nothing_and_leaks_nothing(self) -> None:
        refusal = (422, {"message": "Token request failed", "errors": [
            {"code": "invalid-publisher", "description": f"no publisher for {JWT}"}]})
        http = FakeHttp(OIDC, refusal)
        with self.assertRaisesRegex(tp.PublishError, "invalid-publisher") as caught:
            pypi.publish(self.dist, ENV, http)
        self.assertNotIn(JWT, str(caught.exception))
        self.assertEqual(len(http.requests), 2)

    def test_unexpected_files_stop_before_any_request(self) -> None:
        (self.dist / "extra.txt").write_bytes(b"x")
        http = FakeHttp()
        with self.assertRaises(tp.PublishError):
            pypi.publish(self.dist, ENV, http)
        self.assertEqual(http.requests, [])


class PipeOrderTests(unittest.TestCase):
    def test_the_mask_reaches_a_pipe_before_the_childs_output(self) -> None:
        # A real process writing to a pipe, as on a runner: the parent's stdout
        # is block-buffered and the child writes to the same pipe directly.
        program = f"""
import subprocess, sys
from pathlib import Path
sys.path.append({str(SCRIPTS)!r})
import publish_crates as crates

def http(method, url, headers, body):
    if method == "DELETE":
        return 204, b""
    return 200, (b'{{"value": "j"}}' if method == "GET" else b'{{"token": "{TOKEN}"}}')

def run(argv, cwd, env):
    child = "import os; print(os.environ['CARGO_REGISTRY_TOKEN'])"
    return subprocess.run([sys.executable, "-c", child], env=env).returncode

env = {ENV!r}
sys.exit(crates.publish(Path("."), "demo", env, http, run))
"""
        done = subprocess.run(
            [sys.executable, "-I", "-c", program], capture_output=True, text=True, check=True
        )
        self.assertEqual(done.stdout.splitlines(), [f"::add-mask::{TOKEN}", TOKEN])


class CratesTests(unittest.TestCase):
    def setUp(self) -> None:
        self.calls: list[tuple[list[str], Path, dict]] = []
        self.lines: list[str] = []

    def publish(self, http, status: int = 0, crate: str = "demo", error=None) -> int:
        def run(argv, cwd, env):
            self.calls.append((argv, cwd, dict(env)))
            if error:
                raise error
            return status

        return crates.publish(Path("pkg"), crate, ENV, http, run, self.lines.append)

    def test_exchange_publish_revoke(self) -> None:
        http = FakeHttp(OIDC, MINTED, (204, b""))
        self.assertEqual(self.publish(http), 0)
        self.assertIn("audience=crates.io", http.requests[0][1])
        url = "https://crates.io/api/v1/trusted_publishing/tokens"
        self.assertEqual(http.requests[1][:2], ("POST", url))
        self.assertEqual(json.loads(http.requests[1][3]), {"jwt": JWT})
        self.assertEqual(http.requests[2][:2], ("DELETE", url))
        self.assertEqual(http.requests[2][2]["Authorization"], f"Bearer {TOKEN}")
        argv, cwd, env = self.calls[0]
        self.assertEqual(argv, ["cargo", "publish", "-p", "demo", "--no-verify"])
        self.assertEqual((cwd, env["CARGO_REGISTRY_TOKEN"]), (Path("pkg"), TOKEN))
        self.assertNotIn("ACTIONS_ID_TOKEN_REQUEST_URL", env)
        self.assertEqual(self.lines, [f"::add-mask::{TOKEN}"])

    def test_the_token_is_revoked_when_cargo_fails_or_raises(self) -> None:
        for kwargs in ({"status": 101}, {"error": OSError("no cargo")}):
            http = FakeHttp(OIDC, MINTED, (204, b""))
            if "error" in kwargs:
                with self.assertRaises(OSError):
                    self.publish(http, **kwargs)
            else:
                self.assertEqual(self.publish(http, **kwargs), 101)
            self.assertEqual(http.requests[-1][0], "DELETE")

    def test_a_failed_revocation_warns_without_the_token(self) -> None:
        refusal = (500, {"errors": [{"detail": f"cannot revoke {TOKEN}"}]})
        self.assertEqual(self.publish(FakeHttp(OIDC, MINTED, refusal)), 0)
        self.assertIn("::warning::token revocation failed: HTTP 500", self.lines[-1])
        self.assertNotIn(TOKEN, self.lines[-1])

    def test_a_refused_exchange_or_bad_name_runs_no_cargo(self) -> None:
        refusal = (400, {"errors": [{"detail": "No Trusted Publishing config found"}]})
        with self.assertRaisesRegex(tp.PublishError, "No Trusted Publishing"):
            self.publish(FakeHttp(OIDC, refusal))
        with self.assertRaises(tp.PublishError):
            self.publish(FakeHttp(), crate="--registry=x")
        self.assertEqual(self.calls, [])


if __name__ == "__main__":
    unittest.main()
