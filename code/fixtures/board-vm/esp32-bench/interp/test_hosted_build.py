"""hosted_build.sh: each refusal, and that what it accepts is what it says.

    python3 -I interp/test_hosted_build.py

The "upstream" repository and tarball are made here; nothing is fetched.
"""

from __future__ import annotations

import hashlib
import io
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

LIBRARY = Path(__file__).resolve().parent / "hosted_build.sh"


def call(*words: object) -> subprocess.CompletedProcess:
    """One library function, under the callers' shell options."""
    script = 'set -euo pipefail; source "$0"; "$@"'
    return subprocess.run(
        ["/bin/bash", "-c", script, str(LIBRARY), *map(str, words)],
        capture_output=True,
        text=True,
        check=False,
        timeout=60,
    )


def git(repo: Path, *args: str) -> str:
    env = dict(os.environ, GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_SYSTEM="/dev/null")
    command = ["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@t"]
    r = subprocess.run(
        [*command, *args], env=env, capture_output=True, text=True, check=True
    )
    return r.stdout.strip()


class Hosted(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "upstream"
        (self.repo / "src").mkdir(parents=True)
        (self.repo / "src" / "vm.c").write_text("int vm;\n")
        (self.repo / ".gitignore").write_text("*.o\n")
        git(self.repo, "init", "-q")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "one")
        self.commit = git(self.repo, "rev-parse", "HEAD")

    def refused(self, why: str, *words: object):
        r = call(*words)
        self.assertNotEqual(r.returncode, 0, words)
        self.assertIn(why, r.stderr)

    def test_an_export_is_the_commit_and_nothing_else(self):
        (self.repo / "src" / "stray.c").write_text("untracked")
        (self.repo / "src" / "vm.o").write_text("ignored")
        dest = self.root / "out"
        r = call("hosted_git_export", self.repo, self.commit, dest, "src")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sorted(p.name for p in (dest / "src").iterdir()), ["vm.c"])

    def test_a_wrong_or_short_commit_and_an_edited_checkout_are_refused(self):
        other = "0" * 40
        self.refused("is at", "hosted_git_source", self.repo, other)
        self.refused("not a full commit", "hosted_git_source", self.repo, "")
        self.refused(
            "not a full commit", "hosted_git_source", self.repo, self.commit[:12]
        )
        (self.repo / "src" / "vm.c").write_text("int other;\n")
        self.refused("local changes", "hosted_git_source", self.repo, self.commit)
        self.refused(
            "local changes",
            "hosted_git_export",
            self.repo,
            self.commit,
            self.root / "out",
        )

    def test_a_build_in_place_refuses_an_untracked_file(self):
        words = ("hosted_git_in_place", self.repo, self.commit)
        (self.repo / "src" / "vm.o").write_text("ignored: the build's own")
        clean = call(*words)
        self.assertEqual(clean.returncode, 0, clean.stderr)
        stray = self.repo / "src" / "stray.c"
        stray.write_text("int stray;\n")
        # The export's check allows it, since an export cannot carry it.
        self.assertEqual(
            call("hosted_git_source", self.repo, self.commit).returncode, 0
        )
        self.refused("untracked files", *words)
        stray.unlink()
        (self.repo / "src" / "vm.c").write_text("int other;\n")
        self.refused("local changes", *words)

    def test_a_directory_digest_follows_names_and_contents(self):
        lib = self.root / "lib"
        (lib / "src").mkdir(parents=True)
        (lib / "src" / "a.c").write_text("a")

        def digest() -> str:
            r = call("hosted_dir_digest", lib)
            self.assertEqual(r.returncode, 0, r.stderr)
            return r.stdout.strip()

        first = digest()
        self.assertEqual((len(first), digest()), (64, first))
        (lib / "src" / "a.c").write_text("b")
        changed = digest()
        (lib / "src" / "a.c").rename(lib / "src" / "b.c")
        self.assertEqual(len({first, changed, digest()}), 3)
        (lib / "link").symlink_to(lib / "src")
        self.refused("not a file", "hosted_dir_digest", lib)
        self.refused("no such directory", "hosted_dir_digest", self.root / "none")

    def test_an_export_into_a_used_directory_or_of_no_path_is_refused(self):
        dest = self.root / "used"
        dest.mkdir()
        (dest / ".hidden").write_text("x")
        self.refused("is not empty", "hosted_git_export", self.repo, self.commit, dest)
        self.refused(
            "could not export",
            "hosted_git_export",
            self.repo,
            self.commit,
            self.root / "out",
            "no-such-path",
        )

    def tarball(self) -> tuple[Path, str]:
        path = self.root / "engine.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            info = tarfile.TarInfo("engine/vm.c")
            info.size = 3
            tar.addfile(info, io.BytesIO(b"vm\n"))
        return path, hashlib.sha256(path.read_bytes()).hexdigest()

    def test_a_tarball_is_hashed_before_it_is_opened(self):
        path, digest = self.tarball()
        dest = self.root / "out"
        r = call("hosted_tarball", path, digest, dest)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((dest / "engine" / "vm.c").read_text(), "vm\n")
        self.refused("is not empty", "hosted_tarball", path, digest, dest)
        for want, why in (("0" * 64, "has SHA-256"), ("", "no SHA-256")):
            other = self.root / f"other{len(want)}"
            self.refused(why, "hosted_tarball", path, want, other)
            self.assertFalse(other.exists())
        self.refused("no such file", "hosted_tarball", self.root / "none", digest, dest)

    def test_an_output_directory_is_its_own_or_empty(self):
        out = self.root / "build"
        r = call("hosted_out_dir", out, ".mark", "build_x.sh")
        self.assertEqual(r.returncode, 0, r.stderr)
        (out / "more").write_text("x")
        r = call("hosted_out_dir", out, ".mark", "build_x.sh")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.refused(
            "refusing to write there",
            "hosted_out_dir",
            self.repo,
            ".mark",
            "build_x.sh",
        )
        self.assertFalse((self.repo / ".mark").exists())

    def test_an_input_inside_the_output_is_refused_through_any_name(self):
        out = self.root / "build"
        (out / "inside").mkdir(parents=True)
        link = self.root / "link"
        link.symlink_to(out / "inside")
        for input_dir in (out, out / "inside", link):
            self.refused("is inside", "hosted_outside", out, self.repo, input_dir)
        r = call("hosted_outside", out, self.repo)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.refused("no such directory", "hosted_outside", out, self.root / "none")


if __name__ == "__main__":
    unittest.main()
