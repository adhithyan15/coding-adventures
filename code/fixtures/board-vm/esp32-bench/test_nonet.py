"""nonet.sh, the network-denied build wrapper (BVM21a).

    python3 test_nonet.py

Three fetches a build could make are run inside the wrapper and each must
fail to connect: a direct curl (--noproxy '*', so no proxy setting is what
stops it), CMake's file(DOWNLOAD), and a git fetch over https. Each is first
run outside the wrapper against the same server and must succeed: without
that control, a failure inside proves nothing. Every server listens on
127.0.0.1, so nothing leaves this machine, and each counts the connections it
accepts: "refused" means the server never saw one.

The inside runs also remove the wrapper's second layer (the closed proxy,
git's protocol list) so that what stops them is the operating system alone.

The wrapper must also exit non-zero, without running the command, when the
sandbox cannot be set up: a missing sandbox-exec, one that fails, one that
runs the command without denying anything, and any other sandbox already in
force, above all one that allows a single loopback port (an allow-list
proxy's), which every fixed probe would take for a full denial.

Needs macOS, curl, git, openssl and cmake (on PATH, or named by BVM_CMAKE).
A missing tool fails the test: a missing check is never a pass.
"""

from __future__ import annotations

import http.server
import os
import shutil
import ssl
import subprocess
import sys
import tempfile
import threading
import unittest
from functools import partial
from pathlib import Path

HERE = Path(__file__).resolve().parent
NONET = HERE / "nonet.sh"
SANDBOX = "/usr/bin/sandbox-exec"
# What the wrapper's second layer sets; removed to leave the OS layer alone.
SECOND_LAYER = (
    "GIT_ALLOW_PROTOCOL",
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "all_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
)
BARE = ["env"] + [word for name in SECOND_LAYER for word in ("-u", name)]


def clean_env() -> dict[str, str]:
    """This process's environment without proxy settings, for the controls."""
    return {
        k: v
        for k, v in os.environ.items()
        if not k.lower().endswith("_proxy") and k != "GIT_ALLOW_PROTOCOL"
    }


def run(command: list[str], **kw) -> subprocess.CompletedProcess:
    return subprocess.run(
        command,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
        env=clean_env(),
        **kw,
    )


def inside(command: list[str]) -> subprocess.CompletedProcess:
    return run([str(NONET), *BARE, *command])


class Server:
    """An http(s) server on 127.0.0.1 that counts accepted connections."""

    def __init__(self, root: Path, certificate: tuple[Path, Path] | None = None):
        self.connections = 0
        outer = self

        class Counting(http.server.ThreadingHTTPServer):
            daemon_threads = True

            def get_request(self):
                request = super().get_request()
                outer.connections += 1
                return request

            def handle_error(self, request, client_address):
                pass  # a client that hangs up is not a test failure

        class Quiet(http.server.SimpleHTTPRequestHandler):
            def log_message(self, *_):
                pass

        self.server = Counting(("127.0.0.1", 0), partial(Quiet, directory=str(root)))
        scheme = "http"
        if certificate:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(*certificate)
            self.server.socket = context.wrap_socket(
                self.server.socket, server_side=True
            )
            scheme = "https"
        self.url = f"{scheme}://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def need(tool: str, named: str | None = None) -> str:
    found = named or shutil.which(tool)
    if not found:
        raise AssertionError(f"{tool} is needed and was not found")
    return found


class Denied(unittest.TestCase):
    """The three fetches: each connects outside and cannot inside."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.root = Path(cls.tmp.name)
        cls.site = cls.root / "site"
        cls.site.mkdir()
        (cls.site / "file.txt").write_text("fetched\n")

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def serve(self, certificate=None) -> Server:
        server = Server(self.site, certificate)
        self.addCleanup(server.close)
        return server

    def check(self, outside_cmd: list[str], inside_cmd: list[str], server: Server):
        """The control connects and succeeds; inside the wrapper the same
        fetch fails and the server never sees a connection."""
        control = run(outside_cmd)
        self.assertEqual(control.returncode, 0, control.stderr)
        self.assertGreater(server.connections, 0)
        seen = server.connections
        denied = inside(inside_cmd)
        self.assertNotIn(denied.returncode, (0, 97), denied.stderr)
        self.assertEqual(server.connections, seen)
        return denied

    def test_a_direct_curl_cannot_connect(self):
        server = self.serve()
        curl = [need("curl"), "--noproxy", "*", "-fsS", "--max-time", "20"]
        command = [*curl, f"{server.url}/file.txt"]
        denied = self.check(command, command, server)
        self.assertEqual(denied.returncode, 7, denied.stderr)  # couldn't connect

    def test_a_plain_socket_cannot_connect(self):
        server = self.serve()
        port = server.server.server_address[1]
        code = f"import socket; socket.create_connection(('127.0.0.1', {port}), 20)"
        command = [sys.executable, "-I", "-c", code]
        denied = self.check(command, command, server)
        self.assertIn("PermissionError", denied.stderr)

    def test_a_cmake_download_cannot_connect(self):
        server = self.serve()
        cmake = need("cmake", os.environ.get("BVM_CMAKE"))
        script = self.root / "fetch.cmake"
        script.write_text(
            f'file(DOWNLOAD "{server.url}/file.txt" "${{OUT}}" STATUS status '
            "TIMEOUT 20)\n"
            "list(GET status 0 code)\n"
            "if(NOT code EQUAL 0)\n"
            '  message(FATAL_ERROR "download failed: ${status}")\n'
            "endif()\n"
        )
        command = [cmake, f"-DOUT={self.root / 'out.txt'}", "-P", str(script)]
        denied = self.check(command, command, server)
        self.assertIn("download failed", denied.stderr)

    def test_a_git_fetch_over_https_cannot_connect(self):
        git, openssl = need("git"), need("openssl")
        work, bare = self.root / "work", self.site / "repo.git"
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
        for command in (
            [git, "init", "-q", "-b", "main", str(work)],
            [git, "-C", str(work), *identity, "commit", "-q", "--allow-empty"]
            + ["--no-gpg-sign", "-m", "one"],
            [git, "clone", "-q", "--bare", str(work), str(bare)],
            [git, "-C", str(bare), "update-server-info"],
        ):
            self.assertEqual(run(command).returncode, 0, command)
        key, cert = self.root / "key.pem", self.root / "cert.pem"
        made = run(
            [openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1"]
            + ["-subj", "/CN=127.0.0.1", "-keyout", str(key), "-out", str(cert)]
        )
        self.assertEqual(made.returncode, 0, made.stderr)
        server = self.serve((cert, key))

        def fetch(name: str) -> list[str]:
            repo = self.root / name
            self.assertEqual(run([git, "init", "-q", str(repo)]).returncode, 0)
            return [
                git,
                "-C",
                str(repo),
                "-c",
                "http.sslVerify=false",
                "fetch",
                "-q",
            ] + [
                f"{server.url}/repo.git",
                "main",
            ]

        self.check(fetch("outside"), fetch("inside"), server)
        # And with the second layer in place, as a build would see it.
        seen = server.connections
        self.assertNotEqual(run([str(NONET), *fetch("layered")]).returncode, 0)
        self.assertEqual(server.connections, seen)

    def test_a_wrapped_command_can_wrap_again(self):
        # build_wasm.sh runs build.sh: our profile applies on top of itself.
        nested = inside(["/bin/bash", str(NONET), "/bin/echo", "ran"])
        self.assertEqual(
            (nested.returncode, nested.stdout), (0, "ran\n"), nested.stderr
        )

    def test_the_build_scripts_lines_go_through_the_wrapper_every_time(self):
        # A leftover or inherited BVM_NONET must not skip it.
        line = '[[ ${BVM_NONET:-} == "$$" ]] || exec "$nonet" /bin/bash "$0" "$@"'
        for name in ("build.sh", "interp/wasm/build_wasm.sh",
                     "interp/micropython/build_mpy.sh",
                     "interp/espruino/build_espruino.sh"):  # fmt: skip
            self.assertIn(f"\n{line}\n", (HERE / name).read_text(), name)
        script = self.root / "build.sh"
        script.write_text(
            f"nonet='{NONET}'\n{line}\necho \"$https_proxy ${{BVM_NONET}} $$\"\n"
        )
        for leftover in ("", "1"):
            with self.subTest(leftover=leftover):
                got = run(["env", f"BVM_NONET={leftover}", "/bin/bash", str(script)])
                self.assertEqual(got.returncode, 0, got.stderr)
                proxy, marked, pid = got.stdout.split()
                self.assertEqual((proxy, marked), ("http://127.0.0.1:9", pid))

    def test_a_command_status_is_passed_through(self):
        self.assertEqual(inside(["/bin/bash", "-c", "exit 5"]).returncode, 5)


class FailsClosed(unittest.TestCase):
    """No sandbox, no command: the marker file is what "it ran" would leave."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.marker = self.root / "ran"

    def fake(self, body: str) -> str:
        path = self.root / "fake-sandbox-exec"
        path.write_text(f"#!/bin/bash\n{body}\n")
        path.chmod(0o755)
        return str(path)

    def refused(self, command: list[str]) -> subprocess.CompletedProcess:
        result = run([*command, "/usr/bin/touch", str(self.marker)])
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(self.marker.exists(), "the command ran anyway")
        return result

    def test_the_marker_appears_when_the_sandbox_works(self):
        # The control for every refusal below.
        result = run([str(NONET), "/usr/bin/touch", str(self.marker)])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(self.marker.exists())

    def test_no_sandbox_exec(self):
        missing = str(self.root / "none")
        result = self.refused([str(NONET), "--sandbox-exec", missing])
        self.assertEqual(result.returncode, 97)

    def test_a_sandbox_exec_that_fails(self):
        self.refused([str(NONET), "--sandbox-exec", self.fake("exit 71")])

    def test_a_sandbox_that_denies_nothing(self):
        # Runs the command it is given with the network still open.
        result = self.refused(
            [str(NONET), "--sandbox-exec", self.fake('shift 2; exec "$@"')]
        )
        self.assertEqual(result.returncode, 97)
        self.assertIn("still reachable", result.stderr)

    def partial(self, port: int) -> str:
        """A sandbox that denies the network but for one loopback port."""
        return (
            "(version 1)(allow default)(deny network*)"
            f'(allow network-outbound (remote ip "localhost:{port}"))'
        )

    def test_a_sandbox_that_allows_one_port_is_refused(self):
        server = Server(self.root)
        self.addCleanup(server.close)
        port = server.server.server_address[1]
        outer = [SANDBOX, "-p", self.partial(port)]
        curl = [need("curl"), "--noproxy", "*", "-sS", "--max-time", "20"]
        fetch = [*curl, "-o", "/dev/null", f"{server.url}/"]
        # The control: under that sandbox the command does reach the server.
        control = run([*outer, *fetch])
        self.assertEqual(control.returncode, 0, control.stderr)
        self.assertEqual(server.connections, 1)
        for entry in ([str(NONET)], [str(NONET), "--inside"]):
            with self.subTest(entry=entry[1:]):
                got = run([*outer, "/bin/bash", *entry, *fetch])
                self.assertEqual(got.returncode, 97, got.stderr)
                self.assertEqual(server.connections, 1)

    def test_an_address_a_proxy_variable_names_is_probed(self):
        # A wrapper that "sandboxes" nothing, so only the probes can refuse.
        server = Server(self.root)
        self.addCleanup(server.close)
        fake = self.fake('shift 2; exec "$@"')
        for value in (server.url, server.url.removeprefix("http://")):
            for name in ("https_proxy", "ANY_PROXY"):
                with self.subTest(name=name, value=value):
                    seen = server.connections
                    got = self.refused(
                        ["env", f"{name}={value}", str(NONET), "--sandbox-exec", fake]
                    )
                    self.assertEqual(got.returncode, 97, got.stderr)
                    self.assertGreater(server.connections, seen)

    def test_a_proxys_password_is_never_an_argument(self):
        # A stand-in python3 first on the child's PATH records the arguments
        # the wrapper gives each interpreter, then runs the real one.
        server = Server(self.root)
        self.addCleanup(server.close)
        seen = self.root / "argv"
        shim = self.root / "bin" / "python3"
        shim.parent.mkdir()
        shim.write_text(
            f'#!/bin/bash\nprintf \'%s\\n\' "$@" >> \'{seen}\'\n'
            f'exec \'{sys.executable}\' "$@"\n'
        )
        shim.chmod(0o755)
        secret = "s3cret-" + "pa55"
        proxy = server.url.replace("//", f"//user:{secret}@")
        env = clean_env()
        env.update(PATH=f"{shim.parent}:{env['PATH']}", https_proxy=proxy)
        fake = self.fake('shift 2; exec "$@"')  # only the probes can refuse
        for entry, status in ((["--sandbox-exec", fake], 97), ([], 0)):
            with self.subTest(sandboxed=not entry):
                seen.unlink(missing_ok=True)
                before = server.connections
                got = subprocess.run(
                    [str(NONET), *entry, "/usr/bin/true"],
                    capture_output=True,
                    text=True,
                    timeout=120,
                    check=False,
                    env=env,
                )
                self.assertEqual(got.returncode, status, got.stderr)
                arguments = seen.read_text()
                self.assertIn("connect", arguments)  # the probe was recorded
                self.assertNotIn(secret, arguments)
                self.assertNotIn(secret, got.stdout + got.stderr)
                if status:  # and it did read the proxy: it reached it
                    self.assertGreater(server.connections, before)

    def test_a_profile_that_cannot_be_applied(self):
        # A real failure, no fake: inside another sandbox (one that denies
        # nothing) sandbox-exec cannot apply a second profile.
        self.refused([SANDBOX, "-p", "(version 1)(allow default)", str(NONET)])

    def test_the_inside_entry_point_probes_too(self):
        result = self.refused([str(NONET), "--inside"])
        self.assertEqual(result.returncode, 97)


if __name__ == "__main__":
    unittest.main()
