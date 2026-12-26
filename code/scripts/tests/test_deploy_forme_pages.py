"""deploy_forme_pages.py against a real bare repository on disk.

No network and nothing patched: the "server" is a bare repository reached
through ``file://``; the moment another writer pushes first is reached by
passing ``deploy`` a git runner that does that.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCRIPTS = ROOT / "code/scripts"
SCRIPT = runpy.run_path(str(SCRIPTS / "deploy_forme_pages.py"))
deploy = SCRIPT["deploy"]
main = SCRIPT["main"]
run_git = SCRIPT["run_git"]
git_environment = SCRIPT["git_environment"]
serialise_ownership = SCRIPT["serialise_ownership"]
blob_sha = SCRIPT["blob_sha"]
Author = SCRIPT["Author"]
DeployError = SCRIPT["DeployError"]

ENVIRONMENT = git_environment({"PATH": os.environ.get("PATH", os.defpath)})


def digest(data: bytes) -> str:
    return base64.b64encode(hashlib.sha256(data).digest()).decode()


class Fixture(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.server = self.root / "server.git"
        self.git("init", "--quiet", "--bare", str(self.server), cwd=self.root)
        self.remote = self.server.as_uri()
        self.count = 0
        self.seed = self.root / "seed"
        self.git(
            "init", "--quiet", "--initial-branch=gh-pages", str(self.seed),
            cwd=self.root,
        )
        # The branch before the deploy: our old files, a neighbour owned by
        # nobody, and another Forme site.
        self.commit(
            {"blog/index.html": b"old", "blog/gone.html": b"gone",
             "arithmetic/index.html": b"neighbour", "index.html": b"landing"},
            owners={"blog": ["blog/index.html", "blog/gone.html"],
                    "landing": ["index.html"]},
        )

    def git(self, *arguments: str, cwd: Path) -> str:
        return subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@example.com",
             *arguments],
            cwd=cwd, env=ENVIRONMENT, check=True, capture_output=True, text=True,
        ).stdout

    def commit(self, files: dict, owners: dict | None = None) -> None:
        files = dict(files)
        for name, owned in (owners or {}).items():
            files[f".forme/deployments/{name}.json"] = serialise_ownership(
                name,
                {p: (digest(files[p]), blob_sha(files[p])) for p in owned},
            )
        for path, data in files.items():
            target = self.seed / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        self.git("add", "--all", "--force", cwd=self.seed)
        self.git("commit", "--quiet", "-m", "seed", cwd=self.seed)
        self.git("push", "--quiet", self.remote, "gh-pages", cwd=self.seed)

    def bundle(self, files: dict) -> Path:
        """A deploy input laid out as ``forme build --deploy-input`` does."""
        self.count += 1
        folder = self.root / f"input-{self.count}"
        (folder / "content").mkdir(parents=True)
        entries = {}
        for path, data in files.items():
            raw = hashlib.sha256(data).digest()
            name = base64.urlsafe_b64encode(raw).decode().rstrip("=")
            (folder / "content" / f"{name}.bin").write_bytes(data)
            entries[path] = {
                "outputPath": path, "contentType": "text/html",
                "sizeBytes": len(data), "sha256": digest(data), "source": "extra",
            }
        self.write_manifest(folder, entries)
        return folder

    def write_manifest(self, folder: Path, entries: dict) -> None:
        (folder / "deploy-manifest.json").write_text(
            json.dumps({
                "version": 1, "fileCount": len(entries),
                "totalSizeBytes": sum(e["sizeBytes"] for e in entries.values()),
                "files": entries,
            })
        )

    def publish(self, folder: Path, **extra) -> bool:
        self.count += 1
        work = self.root / f"work-{self.count}"
        work.mkdir()
        options = {
            "input_dir": folder, "owner": "blog", "allowed": ["blog/"],
            "remote": self.remote, "author": Author("bot", "bot@example.com"),
            "environment": ENVIRONMENT, "token": None, "work_root": work,
            "sleep": lambda _: None, "log": lambda _: None,
        }
        return deploy(**{**options, **extra})

    def branch(self) -> dict:
        listing = self.git(
            "ls-tree", "-r", "--name-only", "gh-pages", cwd=self.server
        ).split()
        return {
            path: self.git("show", f"gh-pages:{path}", cwd=self.server)
            for path in listing
        }

    def tip(self) -> str:
        return self.git("rev-parse", "gh-pages", cwd=self.server).strip()

    def refused(self, folder: Path, pattern: str, **extra) -> None:
        before = self.tip()
        with self.assertRaisesRegex(DeployError, pattern):
            self.publish(folder, **extra)
        self.assertEqual(self.tip(), before)


class PublishTests(Fixture):
    def test_publishes_deletes_stale_and_keeps_neighbours(self) -> None:
        self.assertTrue(
            self.publish(self.bundle({"blog/index.html": b"new", "blog/a/b": b"new"}))
        )
        branch = self.branch()
        self.assertEqual(branch["blog/index.html"], "new")
        self.assertEqual(branch["blog/a/b"], "new")  # two paths, one content
        self.assertNotIn("blog/gone.html", branch)
        self.assertEqual(branch["arithmetic/index.html"], "neighbour")
        self.assertEqual(branch["index.html"], "landing")
        record = json.loads(branch[".forme/deployments/blog.json"])
        self.assertEqual(sorted(record["files"]), ["blog/a/b", "blog/index.html"])
        self.assertEqual(record["files"]["blog/a/b"]["gitBlobSha"], blob_sha(b"new"))
        self.assertEqual(
            self.git("log", "-1", "--format=%s", "gh-pages", cwd=self.server),
            "forme deploy: blog\n",
        )

    def test_same_files_again_publish_nothing(self) -> None:
        folder = self.bundle({"blog/index.html": b"new"})
        self.publish(folder)
        before = self.tip()
        self.assertFalse(self.publish(folder))
        self.assertEqual(self.tip(), before)


class RefusalTests(Fixture):
    def test_paths_outside_the_allowed_scope(self) -> None:
        for path in ("arithmetic/evil.html", "evil.html", "blogx/a", "index.html"):
            with self.subTest(path=path):
                self.refused(self.bundle({path: b"x"}), "allowed paths")

    def test_an_exact_entry_allows_only_that_file(self) -> None:
        self.refused(
            self.bundle({"index.html.bak": b"x"}), "allowed paths",
            owner="landing", allowed=["index.html", "assets/"],
        )

    def test_unsafe_paths(self) -> None:
        for path in ("blog/../x", "/blog/a", "blog//a", "blog/.git/config",
                     "blog/a\\b", "blog/a\nb", ".forme/deployments/blog.json"):
            with self.subTest(path=path):
                self.refused(self.renamed(path), "unsafe output path")

    def renamed(self, path: str) -> Path:
        folder = self.bundle({"blog/ok": b"x"})
        entry = json.loads((folder / "deploy-manifest.json").read_text())["files"]
        self.write_manifest(folder, {path: {**entry["blog/ok"], "outputPath": path}})
        return folder

    def test_tampered_content(self) -> None:
        folder = self.bundle({"blog/a": b"x"})
        next((folder / "content").iterdir()).write_bytes(b"y")
        self.refused(folder, "SHA-256")

    def test_content_that_is_a_link(self) -> None:
        folder = self.bundle({"blog/a": b"x"})
        store = next((folder / "content").iterdir())
        outside = self.root / "outside"
        outside.write_bytes(b"x")
        store.unlink()
        store.symlink_to(outside)
        self.refused(folder, "regular file")

    def test_never_overwrites_a_file_it_does_not_own(self) -> None:
        self.commit({"blog/hand-made.html": b"keep"})
        self.refused(self.bundle({"blog/hand-made.html": b"x"}), "do not own")

    def test_never_takes_another_sites_path(self) -> None:
        self.refused(
            self.bundle({"index.html": b"x"}), "another site",
            allowed=["index.html"],
        )

    def test_file_and_directory_clashes(self) -> None:
        self.refused(self.bundle({"blog/index.html/x": b"x"}), "in the way")
        self.commit({"blog/sub/page": b"keep"})
        self.refused(self.bundle({"blog/sub": b"x"}), "replace a directory")

    def test_a_missing_ownership_record(self) -> None:
        self.refused(
            self.bundle({"blog/a": b"x"}), "no ownership record", owner="products"
        )

    def test_an_old_owned_file_outside_the_scope_is_not_deleted(self) -> None:
        self.refused(
            self.bundle({"blog/a": b"x"}), "outside the allowed",
            allowed=["blog/a"],
        )


class RaceTests(Fixture):
    def racing(self, files: dict, owners: dict | None = None):
        done = []

        def git(arguments, cwd, environment):
            if arguments[0] == "push" and not done:
                done.append(True)
                self.commit(files, owners)
            return run_git(arguments, cwd, environment)

        return git

    def test_another_site_moving_the_branch_is_kept(self) -> None:
        git = self.racing({"arithmetic/new.html": b"theirs"})
        self.assertTrue(self.publish(self.bundle({"blog/index.html": b"new"}), git=git))
        branch = self.branch()
        self.assertEqual(branch["arithmetic/new.html"], "theirs")
        self.assertEqual(branch["blog/index.html"], "new")

    def test_another_deploy_of_this_site_wins(self) -> None:
        git = self.racing(
            {"blog/index.html": b"newer"}, {"blog": ["blog/index.html"]}
        )
        with self.assertRaisesRegex(DeployError, "got there first"):
            self.publish(self.bundle({"blog/index.html": b"older"}), git=git)
        self.assertEqual(self.branch()["blog/index.html"], "newer")


class CommandLineTests(Fixture):
    def test_runs_isolated_as_the_workflow_does(self) -> None:
        folder = self.bundle({"blog/index.html": b"cli"})
        subprocess.run(
            [sys.executable, "-I", str(SCRIPTS / "deploy_forme_pages.py"),
             "--input-dir", str(folder), "--owner", "blog", "--allow", "blog/",
             "--remote", self.remote],
            cwd=self.root, check=True, capture_output=True,
            env={**ENVIRONMENT, "GITHUB_ACTOR": "bot"},
        )
        self.assertEqual(self.branch()["blog/index.html"], "cli")

    def test_no_token_and_no_remote_fails(self) -> None:
        self.assertEqual(
            main(["--input-dir", "x", "--owner", "blog", "--allow", "blog/"], {}), 1
        )


class WorkflowTests(unittest.TestCase):
    """The three Forme site workflows keep npm away from the write token."""

    def jobs(self, name: str) -> dict:
        text = (ROOT / f".github/workflows/deploy-{name}.yml").read_text("utf-8")
        parts = re.split(r"(?m)^  (?=[a-z-]+:$)", text.split("\njobs:\n", 1)[1])
        return {
            part.split(":", 1)[0]: "\n".join(
                line for line in part.splitlines()
                if not line.lstrip().startswith("#")
            )
            for part in parts
            if re.match(r"[a-z-]+:\n", part)
        }

    def test_only_the_publisher_job_writes(self) -> None:
        for name in ("blog", "products", "root"):
            with self.subTest(workflow=name):
                jobs = self.jobs(name)
                self.assertEqual(sorted(jobs), ["build", "deploy", "verify-live"])
                self.assertNotIn(": write", jobs["build"] + jobs["verify-live"])
                publisher = jobs["deploy"]
                self.assertNotRegex(publisher, r"npm|npx|node|forme deploy")
                self.assertEqual(
                    re.findall(r"uses: ([\w/-]+)@", publisher),
                    ["actions/checkout", "actions/download-artifact"],
                )
                self.assertEqual(publisher.count("run:"), 1)

    def test_each_site_may_write_only_its_own_routes(self) -> None:
        routes = (ROOT / "code/sites/products/route-preservation.ts").read_text("utf-8")
        products = re.search(r"OWNED_PREFIXES[^=]*= \[(.*?)\]", routes)[1]
        expected = {
            "blog": ["blog/", "terminal/"],
            "products": re.findall(r'"([^"]+)"', products),
            "root": ["index.html", "assets/"],
        }
        for name, allowed in expected.items():
            with self.subTest(workflow=name):
                self.assertEqual(
                    re.findall(r"--allow (\S+)", self.jobs(name)["deploy"]), allowed
                )


if __name__ == "__main__":
    unittest.main()
