"""Test our setup-uv and setup-chrome actions without installing anything.

These two actions decide which ``uv`` and which browser run in CI, so their
behaviour is tested, not just their shape. The real ``run:`` text of each action
is executed with stand-in programs that only record how they were called, and
``install.py`` is driven with small archives made here. No network is used.
"""

from __future__ import annotations

import contextlib
import hashlib
import importlib.machinery
import importlib.util
import io
import json
import os
import shutil
import stat
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
UV = ROOT / ".github/actions/setup-uv"
CHROME = ROOT / ".github/actions/setup-chrome"
UV_USE = "./.github/actions/setup-uv"
CHROME_USE = "./.github/actions/setup-chrome"



class _NoBytecodeLoader(importlib.machinery.SourceFileLoader):
    """Load a source file without leaving __pycache__ in the action's directory."""

    def set_data(self, *args: object, **kwargs: object) -> None:
        return None


loader = _NoBytecodeLoader("setup_chrome_install", str(CHROME / "install.py"))
spec = importlib.util.spec_from_file_location(loader.name, loader.path, loader=loader)
assert spec is not None
chrome = importlib.util.module_from_spec(spec)
loader.exec_module(chrome)


def steps_using(use: str):
    """Yield (workflow name, job steps, index) for every call of ``use``."""
    for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
        document = yaml.safe_load(path.read_text(encoding="utf-8"))
        for job in (document.get("jobs") or {}).values():
            steps = job.get("steps") or []
            for index, step in enumerate(steps):
                if step.get("uses") == use:
                    yield path.name, steps, index


class CallSiteTests(unittest.TestCase):
    def test_every_caller_checks_out_the_repository_first(self) -> None:
        # A local action is read from the job's workspace: without an earlier
        # checkout that includes `.github/actions` the step cannot start.
        ci = yaml.safe_load((ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8"))
        lean = ci["env"]["LEAN_SPARSE_PATTERNS"]
        for use in (UV_USE, CHROME_USE):
            found = 0
            for name, steps, index in steps_using(use):
                found += 1
                checkouts = [
                    s for s in steps[:index]
                    if str(s.get("uses", "")).startswith("actions/checkout@")
                ]
                self.assertTrue(checkouts, f"{name}: {use} before any checkout")
                # A sparse list must start from everything (`/*`) and never
                # take away what the actions need.
                sparse = str((checkouts[-1].get("with") or {}).get("sparse-checkout", ""))
                if sparse.startswith("${{"):
                    # Either the lean list or, conditionally, a full checkout.
                    self.assertIn("env.LEAN_SPARSE_PATTERNS", sparse, name)
                    sparse = lean
                if sparse:
                    patterns = sparse.split()
                    self.assertEqual(patterns[0], "/*", name)
                    self.assertFalse([p for p in patterns
                                      if p.startswith(("!/.github", "!/code/scripts"))], name)
            self.assertGreater(found, 0, f"no workflow uses {use}")

    def test_uv_callers_ask_for_the_pinned_version(self) -> None:
        requirements = (UV / "requirements.txt").read_text(encoding="utf-8")
        for name, steps, index in steps_using(UV_USE):
            wanted = steps[index]["with"]["version"]
            self.assertIn(f"\nuv=={wanted} \\\n", requirements, name)

    def test_chrome_callers_ask_for_a_reviewed_version(self) -> None:
        table = json.loads((CHROME / "checksums.json").read_text(encoding="utf-8"))
        for name, steps, index in steps_using(CHROME_USE):
            version = str(steps[index]["with"]["chrome-version"])
            self.assertIn(version, table, name)
        for platforms in table.values():
            for digest in platforms.values():
                self.assertRegex(digest, r"\A[0-9a-f]{64}\Z")

    def test_every_requirement_is_hashed(self) -> None:
        lines = [
            line.strip() for line in
            (UV / "requirements.txt").read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        ]
        self.assertTrue(lines[0].startswith("uv=="))
        self.assertGreater(len(lines), 1)
        for line in lines[1:]:
            self.assertRegex(line, r"\A--hash=sha256:[0-9a-f]{64}( \\)?\Z")


def run_step(action: Path, number: int, env: dict[str, str]) -> subprocess.CompletedProcess:
    document = yaml.safe_load((action / "action.yml").read_text(encoding="utf-8"))
    script = document["runs"]["steps"][number]["run"]
    return subprocess.run(
        ["bash", "--noprofile", "--norc", "-c", script],
        env={"PATH": os.environ["PATH"], **env},
        capture_output=True, text=True, check=False,
    )


@unittest.skipIf(os.name == "nt" or shutil.which("bash") is None, "needs a POSIX bash")
class UvScriptTests(unittest.TestCase):
    """``python3`` is replaced by a fake that plays venv and pip."""

    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name)
        self.calls = self.tmp / "calls"
        self.path_file = self.tmp / "github_path"
        bin_dir = self.tmp / "fake"
        bin_dir.mkdir()
        # `python3 -I -m venv --clear DIR` creates DIR/bin/{python,uv,uvx}.
        fake = bin_dir / "python3"
        fake.write_text(
            "#!/bin/sh\n"
            f"echo \"$@\" >> '{self.calls}'\n"
            "[ \"$3\" = venv ] || exit 0\n"
            "mkdir -p \"$5/bin\"\n"
            "cp \"$0\" \"$5/bin/python\"\n"
            "printf '#!/bin/sh\\necho uv %s\\n' \"$FAKE_UV\" > \"$5/bin/uv\"\n"
            "cp \"$5/bin/uv\" \"$5/bin/uvx\"\n"
            "chmod +x \"$5/bin/uv\" \"$5/bin/uvx\"\n",
            encoding="utf-8",
        )
        fake.chmod(0o755)
        self.env = {
            "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}",
            "RUNNER_OS": "Linux",
            "RUNNER_TEMP": str(self.tmp / "temp"),
            "GITHUB_PATH": str(self.path_file),
            "GITHUB_ACTION_PATH": str(UV),
            "UV_PIN": "0.13.7",
            "FAKE_UV": "0.13.7",
        }

    def test_installs_with_hashes_and_exports_only_uv(self) -> None:
        done = run_step(UV, 0, self.env)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("--require-hashes", self.calls.read_text(encoding="utf-8"))
        exported = Path(self.path_file.read_text(encoding="utf-8").strip())
        self.assertEqual(sorted(p.name for p in exported.iterdir()), ["uv", "uvx"])

    def test_bad_versions_stop_before_anything_runs(self) -> None:
        for value in ("", "latest", "0.13", "0.13.7;id", "$(id)", "0.13.6", "--index-url"):
            with self.subTest(value=value):
                done = run_step(UV, 0, {**self.env, "UV_PIN": value})
                self.assertNotEqual(done.returncode, 0)
                self.assertFalse(self.calls.exists())
                self.assertFalse(self.path_file.exists())

    def test_the_wrong_uv_is_not_put_on_path(self) -> None:
        done = run_step(UV, 0, {**self.env, "FAKE_UV": "0.13.70"})
        self.assertNotEqual(done.returncode, 0)
        self.assertFalse(self.path_file.exists())


@unittest.skipIf(os.name == "nt" or shutil.which("bash") is None, "needs a POSIX bash")
class ChromeDependencyStepTests(unittest.TestCase):
    def run_with(self, value: str, runner_os: str = "Linux"):
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "code/scripts/ci/apt-install.sh"
            script.parent.mkdir(parents=True)
            script.write_text('echo "APT $*"\n', encoding="utf-8")
            return run_step(CHROME, 0, {
                "INSTALL_DEPENDENCIES": value,
                "RUNNER_OS": runner_os,
                "GITHUB_WORKSPACE": tmp,
            })

    def test_only_linux_with_true_reaches_apt(self) -> None:
        done = self.run_with("true")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("APT --no-install-recommends libasound2t64", done.stdout)
        for done in (self.run_with("false"), self.run_with("true", "Windows")):
            self.assertEqual((done.returncode, done.stdout), (0, ""))

    def test_other_values_fail(self) -> None:
        for value in ("", "yes", "TRUE", "true; id"):
            with self.subTest(value=value):
                done = self.run_with(value)
                self.assertNotEqual(done.returncode, 0)
                self.assertNotIn("APT", done.stdout)


VERSION = "1.2.3.4"


def archive(entries: dict[str, int] | None = None) -> bytes:
    """A small stand-in for the Chrome zip: name -> Unix mode."""
    entries = entries or {"chrome-linux64/chrome": 0o100755,
                          "chrome-linux64/locales/en.pak": 0o100644}
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as bundle:
        for name, mode in entries.items():
            info = zipfile.ZipInfo(name)
            info.external_attr = mode << 16
            bundle.writestr(info, b"content")
    return buffer.getvalue()


class ChromeInstallTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name)
        self.env = {
            "RUNNER_OS": "Linux", "RUNNER_ARCH": "X64", "CHROME_VERSION": VERSION,
            "RUNNER_TOOL_CACHE": str(self.tmp / "cache"),
            "RUNNER_TEMP": str(self.tmp),
            "GITHUB_OUTPUT": str(self.tmp / "output"),
            "GITHUB_PATH": str(self.tmp / "path"),
        }

    def install(self, payload: bytes, digest: str | None = None,
                reported: str = VERSION, **env: str) -> Path:
        checksums = self.tmp / "checksums.json"
        digest = digest or hashlib.sha256(payload).hexdigest()
        checksums.write_text(json.dumps({VERSION: {"linux64": digest}}), encoding="utf-8")
        self.urls: list[str] = []

        def fetch(url: str, target: Path) -> None:
            self.urls.append(url)
            target.write_bytes(payload)

        return chrome.install({**self.env, **env}, checksums, fetch,
                              lambda binary, platform: reported)

    def refused(self, message: str, *args, **kwargs) -> None:
        with self.assertRaisesRegex(chrome.SetupError, message):
            self.install(*args, **kwargs)
        self.assertFalse((self.tmp / "output").exists())
        self.assertFalse((self.tmp / "path").exists())

    def test_a_verified_archive_is_installed_and_reported(self) -> None:
        binary = self.install(archive())
        self.assertEqual(binary.parent.parent.parent.parent, self.tmp / "cache")
        self.assertEqual(self.urls, [
            f"{chrome.BASE_URL}/{VERSION}/linux64/chrome-linux64.zip"])
        output = (self.tmp / "output").read_text(encoding="utf-8")
        self.assertIn(f"chrome-path={binary}\n", output)
        self.assertIn(f"chrome-version={VERSION}\n", output)
        if os.name != "nt":
            self.assertEqual(stat.S_IMODE(binary.stat().st_mode), 0o755)

    def test_a_different_file_is_never_unpacked(self) -> None:
        self.refused("SHA-256 mismatch", archive(), digest="0" * 64)
        self.assertFalse((self.tmp / "cache").exists())

    def test_hostile_entries_are_refused(self) -> None:
        for name, mode in (
            ("chrome-linux64/../escape", 0o100644),
            ("/etc/passwd", 0o100644),
            ("elsewhere/chrome", 0o100755),
            ("chrome-linux64/link", stat.S_IFLNK | 0o777),
        ):
            with self.subTest(name=name):
                self.refused("unsafe archive entry", archive({name: mode}))

    def test_missing_binary_and_wrong_version(self) -> None:
        self.refused("executable is missing", archive({"chrome-linux64/x": 0o100644}))
        self.refused("reports 9.9.9.9", archive(), reported="9.9.9.9")

    def test_bad_requests_download_nothing(self) -> None:
        for env, message in (
            ({"CHROME_VERSION": "stable"}, "four numbers"),
            ({"CHROME_VERSION": "1.2.3.4/../x"}, "four numbers"),
            ({"CHROME_VERSION": "9.9.9.9"}, "no reviewed checksum"),
            ({"RUNNER_OS": "macOS", "RUNNER_ARCH": "ARM64"}, "unsupported runner"),
            ({"GITHUB_OUTPUT": ""}, "missing environment"),
        ):
            with self.subTest(env=env):
                self.refused(message, archive(), **env)
                self.assertEqual(self.urls, [])

    def test_an_old_python_is_refused_with_a_message(self) -> None:
        # The empty environment would also fail; only the message tells them apart.
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(chrome.main({}, python=(3, 10, 12)), 1)
        self.assertIn("needs Python 3.11 or later, got 3.10.12", output.getvalue())

    def test_download_retries_then_fails_loudly(self) -> None:
        attempts: list[str] = []

        def broken(url: str, timeout: int):
            attempts.append(url)
            raise OSError("reset")

        with self.assertRaisesRegex(chrome.SetupError, "could not download"):
            chrome.download("https://example.invalid/x", self.tmp / "z",
                            broken, lambda seconds: None)
        self.assertEqual(len(attempts), chrome.ATTEMPTS)


if __name__ == "__main__":
    unittest.main()
