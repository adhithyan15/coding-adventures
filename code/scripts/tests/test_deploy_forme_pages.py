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
import time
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
Run = SCRIPT["Run"]
output_path = SCRIPT["output_path"]
log_value = SCRIPT["log_value"]
add_setting = git_environment.__globals__["add_setting"]

WORKFLOW = "o/r/.github/workflows/deploy-blog.yml"
ORDER = ".forme/publish-order/blog.json"
TOKEN = "ghs_not_a_real_token"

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
            "run": Run(WORKFLOW, 10),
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


class HostileInputTests(Fixture):
    def linked(self, folder: Path, name: str) -> Path:
        """Move ``folder/name`` aside and leave a symbolic link in its place."""
        real = self.root / f"real-{name}-{self.count}"
        (folder / name).rename(real)
        (folder / name).symlink_to(real)
        return folder

    def test_a_manifest_that_is_a_link(self) -> None:
        folder = self.bundle({"blog/a": b"x"})
        self.refused(self.linked(folder, "deploy-manifest.json"), "regular file")

    def test_a_content_directory_that_is_a_link(self) -> None:
        folder = self.bundle({"blog/a": b"x"})
        self.refused(self.linked(folder, "content"), "not a deploy input")

    def test_an_input_directory_that_is_a_link(self) -> None:
        link = self.root / "input-link"
        link.symlink_to(self.bundle({"blog/a": b"x"}))
        self.refused(link, "not a deploy input")

    def test_a_nul_in_a_name(self) -> None:
        folder = self.bundle({"blog/ok": b"x"})
        entry = json.loads((folder / "deploy-manifest.json").read_text())["files"]
        name = "blog/a\x00b"
        self.write_manifest(folder, {name: {**entry["blog/ok"], "outputPath": name}})
        self.refused(folder, "unsafe output path")

    def test_an_owner_that_is_a_path(self) -> None:
        for owner in ("../x", "a/b", "Blog", ""):
            with self.subTest(owner=owner):
                self.refused(
                    self.bundle({"blog/a": b"x"}), "unsafe deployment owner",
                    owner=owner,
                )

    def test_names_forme_reserves(self) -> None:
        # The rules of validateOutputPath in forme-deploy-runner-core.
        for name in (
            "constructor", "prototype", "__proto__", "con", "CON.txt", "prn",
            "aux", "Aux.tar.gz", "nul.json", "com1", "lpt9.html", "a.", "a ",
            "a:b", "C:", "a\\b", "x" * 256,
        ):
            for path in (f"blog/{name}", f"blog/{name}/page"):
                with (
                    self.subTest(path=path),
                    self.assertRaisesRegex(DeployError, "unsafe output path"),
                ):
                    output_path(path)
        self.refused(self.bundle({"blog/con.txt": b"x"}), "unsafe output path")

    def test_names_forme_accepts(self) -> None:
        for name in (
            "console", "com0", "com10", "auxiliary.txt", "Constructor",
            "prototype.js", "x" * 255,
        ):
            with self.subTest(name=name):
                self.assertEqual(output_path(f"blog/{name}"), f"blog/{name}")

    def test_an_unusable_ownership_record(self) -> None:
        for data, message in (
            (b"not json", "not valid JSON"),
            (b"[]", "not a JSON object"),
            (b'{"version":1,"version":1}', "not valid JSON"),
            (b'{"version":1,"owner":"other","destination":"","files":{}}',
             "unusable ownership"),
            (b"\xff\xfe", "not UTF-8"),
        ):
            with self.subTest(data=data):
                self.commit({".forme/deployments/blog.json": data})
                self.refused(self.bundle({"blog/index.html": b"x"}), message)

    def test_an_unusable_publish_order_record(self) -> None:
        for data in (
            b"nonsense",
            b'{"version":1,"owner":"blog","workflow":"w","runNumber":true}',
            b'{"version":1,"owner":"blog","workflow":"w","runNumber":"9"}',
        ):
            with self.subTest(data=data):
                self.commit({ORDER: data})
                self.refused(
                    self.bundle({"blog/index.html": b"x"}),
                    "not valid JSON|publish-order",
                )

    def test_git_output_that_is_not_utf8_is_a_clean_error(self) -> None:
        self.commit({os.fsdecode(b"arithmetic/\xff"): b"x"})
        self.refused(self.bundle({"blog/index.html": b"x"}), "not UTF-8")


class RunOrderTests(Fixture):
    def publish_run(self, number: int, text: bytes, workflow=WORKFLOW) -> bool:
        return self.publish(
            self.bundle({"blog/index.html": text}), run=Run(workflow, number)
        )

    def test_an_older_run_does_not_roll_the_site_back(self) -> None:
        self.assertTrue(self.publish_run(8, b"eight"))
        before, said = self.tip(), []
        published = self.publish(
            self.bundle({"blog/index.html": b"seven"}),
            run=Run(WORKFLOW, 7), log=said.append,
        )
        self.assertFalse(published)
        self.assertEqual(self.tip(), before)
        self.assertTrue(said[-1].startswith("::warning::"), said)

    def test_the_same_run_again_and_a_later_run_publish(self) -> None:
        self.assertTrue(self.publish_run(8, b"eight"))
        self.assertTrue(self.publish_run(8, b"rebuilt"))
        self.assertTrue(self.publish_run(9, b"nine"))
        self.assertEqual(self.branch()["blog/index.html"], "nine")

    def test_unchanged_files_still_advance_the_record(self) -> None:
        self.assertTrue(self.publish_run(8, b"same"))
        self.assertTrue(self.publish_run(10, b"same"))
        self.assertFalse(self.publish_run(9, b"between"))
        self.assertEqual(self.branch()["blog/index.html"], "same")

    def test_another_workflow_is_refused_until_the_record_is_deleted(self) -> None:
        renamed = "o/r/.github/workflows/publish-blog.yml"
        self.assertTrue(self.publish_run(80, b"old name"))
        # Lower, equal and higher numbers: they are not comparable, so none pass.
        for number in (1, 80, 81):
            with self.subTest(number=number):
                self.refused(
                    self.bundle({"blog/index.html": b"new name"}),
                    f"belongs to workflow {WORKFLOW!r}; if the workflow file or "
                    "the repository was renamed or moved, delete "
                    f"{ORDER} on gh-pages to reset",
                    run=Run(renamed, number),
                )
        self.git("pull", "--quiet", self.remote, "gh-pages", cwd=self.seed)
        (self.seed / ORDER).unlink()
        self.commit({})
        self.assertTrue(self.publish_run(1, b"new name", workflow=renamed))
        # The old file's re-run can no longer roll the site back.
        self.refused(
            self.bundle({"blog/index.html": b"old name"}), "belongs to workflow",
            run=Run(WORKFLOW, 80),
        )

    def test_a_symlink_at_the_order_path_is_refused(self) -> None:
        # The link's target is a well-formed older record, so only the mode
        # check stands between it and a publish.
        link = self.seed / ORDER
        link.parent.mkdir(parents=True)
        link.symlink_to(SCRIPT["serialise_order"]("blog", Run(WORKFLOW, 1)).decode())
        self.commit({})
        self.refused(
            self.bundle({"blog/index.html": b"new"}),
            "unexpected publish-order entry",
        )

    def test_a_newer_run_that_wins_the_race_is_kept(self) -> None:
        done = []

        def git(arguments, cwd, environment):
            if arguments[0] == "push" and not done:
                done.append(True)
                self.publish_run(11, b"newer")
            return run_git(arguments, cwd, environment)

        self.assertFalse(
            self.publish(self.bundle({"blog/index.html": b"older"}), git=git)
        )
        self.assertEqual(self.branch()["blog/index.html"], "newer")


class PushFailureTests(Fixture):
    def flaky(self, *, lands: bool, fetch_fails: bool, meanwhile=None):
        """A runner whose first push reports failure, delivered or not."""
        pushed: list[str] = []

        def git(arguments, cwd, environment):
            if arguments[0] == "push":
                pushed.append(arguments[-1])
                if len(pushed) == 1:
                    if lands:
                        run_git(arguments, cwd, environment)
                    if meanwhile:
                        meanwhile()
                    return subprocess.CompletedProcess(arguments, 1, "", "boom")
            if arguments[0] == "fetch" and fetch_fails:
                return subprocess.CompletedProcess(arguments, 1, "", "boom")
            return run_git(arguments, cwd, environment)

        return git, pushed

    def later_clock(self, _: float) -> None:
        """Between attempts, move on so a rebuilt commit would differ."""
        time.sleep(1.1)

    def test_a_push_that_did_not_land_is_retried(self) -> None:
        for fetch_fails in (False, True):
            with self.subTest(fetch_fails=fetch_fails):
                text = f"new {fetch_fails}".encode()
                git, pushed = self.flaky(lands=False, fetch_fails=fetch_fails)
                self.assertTrue(
                    self.publish(self.bundle({"blog/index.html": text}), git=git)
                )
                self.assertEqual(len(pushed), 2)
                self.assertEqual(pushed[0], pushed[1])
                self.assertEqual(self.branch()["blog/index.html"], text.decode())

    def test_landed_but_reported_failed_and_the_fetch_fails_too(self) -> None:
        git, pushed = self.flaky(lands=True, fetch_fails=True)
        self.assertTrue(
            self.publish(
                self.bundle({"blog/index.html": b"new"}),
                git=git, sleep=self.later_clock,
            )
        )
        self.assertEqual(len(pushed), 2)
        self.assertEqual(pushed[0], pushed[1])
        self.assertEqual(self.tip(), pushed[0].split(":")[0])

    def test_landed_then_another_site_moved_the_branch(self) -> None:
        def meanwhile() -> None:
            self.git("pull", "--quiet", self.remote, "gh-pages", cwd=self.seed)
            self.commit({"arithmetic/new.html": b"theirs"})

        git, pushed = self.flaky(lands=True, fetch_fails=False, meanwhile=meanwhile)
        self.assertTrue(
            self.publish(self.bundle({"blog/index.html": b"new"}), git=git)
        )
        self.assertEqual(len(pushed), 1)
        self.assertEqual(self.branch()["arithmetic/new.html"], "theirs")

    def another_site_publishes(self) -> None:
        self.git("pull", "--quiet", self.remote, "gh-pages", cwd=self.seed)
        self.commit({"arithmetic/new.html": b"theirs"})

    def test_a_failed_repair_is_not_reported_as_published(self) -> None:
        # The branch already holds both of this run's records; only a file was
        # changed by hand. The records at the new tip prove nothing.
        folder = self.bundle({"blog/index.html": b"ours"})
        self.publish(folder)
        self.git("pull", "--quiet", self.remote, "gh-pages", cwd=self.seed)
        self.commit({"blog/index.html": b"defaced"})
        git, pushed = self.flaky(
            lands=False, fetch_fails=False, meanwhile=self.another_site_publishes
        )
        self.assertTrue(self.publish(folder, git=git))
        self.assertEqual(len(pushed), 2)
        self.assertNotEqual(pushed[0], pushed[1])  # rebuilt on the new tip
        self.assertEqual(self.branch()["blog/index.html"], "ours")
        self.assertEqual(self.branch()["arithmetic/new.html"], "theirs")

    def test_landed_then_one_of_our_files_was_changed(self) -> None:
        def meanwhile() -> None:
            self.git("pull", "--quiet", self.remote, "gh-pages", cwd=self.seed)
            self.commit({"blog/index.html": b"defaced"})

        git, pushed = self.flaky(lands=True, fetch_fails=False, meanwhile=meanwhile)
        self.assertTrue(
            self.publish(self.bundle({"blog/index.html": b"ours"}), git=git)
        )
        self.assertEqual(len(pushed), 2)
        self.assertEqual(self.branch()["blog/index.html"], "ours")

    def test_gives_up_when_every_push_fails(self) -> None:
        def git(arguments, cwd, environment):
            if arguments[0] == "push":
                return subprocess.CompletedProcess(arguments, 1, "", "boom")
            return run_git(arguments, cwd, environment)

        self.refused(
            self.bundle({"blog/index.html": b"new"}), "gave up .*boom", git=git
        )


class TokenTests(Fixture):
    def test_the_token_is_never_in_argv_or_git_config(self) -> None:
        url = "https://git.invalid/owner/repo.git"
        secrets = (TOKEN, base64.b64encode(f"x-access-token:{TOKEN}".encode()).decode())
        calls, configs = [], []

        def git(arguments, cwd, environment):
            # git itself sends the https URL to the local repository, so the
            # publisher behaves exactly as it does against a real server.
            local = dict(environment)
            add_setting(local, f"url.{self.remote}.insteadOf", url)
            result = run_git(arguments, cwd, local)
            calls.append((list(arguments), dict(environment)))
            config = Path(cwd) / ".git" / "config"
            if config.is_file():
                configs.append(config.read_text("utf-8"))
            return result

        self.assertTrue(
            self.publish(
                self.bundle({"blog/index.html": b"new"}),
                remote=url, token=TOKEN, git=git,
                environment={**ENVIRONMENT, "GH_TOKEN": TOKEN},
            )
        )
        self.assertIn(url, configs[-1])
        for text in [*configs, *(" ".join(arguments) for arguments, _ in calls)]:
            for secret in secrets:
                self.assertNotIn(secret, text)
        for arguments, environment in calls:
            sent = any(secrets[1] in value for value in environment.values())
            self.assertEqual(sent, arguments[0] in {"clone", "push", "fetch"})
            self.assertNotIn("GH_TOKEN", environment)


#: Each tries to get a GitHub Actions command into the log. None holds a "/", so
#: each can also be part of one file name on the branch.
HOSTILE = (
    "\n::error::x",
    "\r::error::x",
    "\u2028::error::x",
    "\x85::error::x",
    "##[add-mask]zz",
    "###[add-mask]:::zz",
)


class LogInjectionTests(Fixture):
    """Untrusted text never becomes a log command, whatever message quotes it."""

    def harmless(self, message: str) -> None:
        self.assertNotIn("##[", message)
        self.assertEqual(len(message.splitlines()), 1, repr(message))
        self.assertFalse(message.lstrip().startswith("::"), repr(message))
        self.assertNotIn("::", message)

    def message(self, folder: Path, pattern: str, **extra) -> None:
        with self.assertRaisesRegex(DeployError, pattern) as caught:
            self.publish(folder, **extra)
        self.harmless(str(caught.exception))

    def remove(self, path: str) -> None:
        (self.seed / path).unlink()
        self.commit({})

    def test_the_helper_keeps_the_value_readable(self) -> None:
        self.assertEqual(log_value("blog/a"), "'blog/a'")
        for value in HOSTILE:
            with self.subTest(value=value):
                self.harmless(log_value(value))
                self.harmless(log_value([value]))

    def test_an_output_path_from_the_build(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                folder = self.bundle({"blog/ok": b"x"})
                manifest = folder / "deploy-manifest.json"
                entry = json.loads(manifest.read_text())["files"]["blog/ok"]
                name = f"blog/{value}"
                self.write_manifest(folder, {name: {**entry, "outputPath": name}})
                self.message(folder, "unsafe output path")

    def test_the_workflow_in_the_publish_order_record(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                record = {
                    "version": 1, "owner": "blog", "workflow": value,
                    "runNumber": 1,
                }
                self.commit({ORDER: json.dumps(record).encode()})
                self.message(
                    self.bundle({"blog/index.html": b"x"}), "belongs to workflow"
                )

    def test_a_shared_path_in_the_ownership_records(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                for owner in ("blog", "landing"):
                    record = {
                        "version": 1, "owner": owner, "destination": "",
                        "files": {f"blog/{value}": {}},
                    }
                    path = f".forme/deployments/{owner}.json"
                    self.commit({path: json.dumps(record).encode()})
                self.message(
                    self.bundle({"blog/index.html": b"x"}), "another site owns"
                )

    def test_a_file_name_among_the_ownership_records(self) -> None:
        for value in HOSTILE:
            for suffix, data, pattern in (
                ("", b"{}", "unexpected ownership entry"),
                (".json", b"{}", "unusable ownership record"),
                (".json", b"nonsense", "not valid JSON"),
                (".json", b"[]", "not a JSON object"),
            ):
                with self.subTest(value=value, pattern=pattern):
                    path = f".forme/deployments/x{value}{suffix}"
                    self.commit({path: data})
                    self.message(self.bundle({"blog/index.html": b"x"}), pattern)
                    self.remove(path)

    def test_an_input_directory_and_an_owner(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                self.message(self.root / value, "not a deploy input")
                self.message(
                    self.bundle({"blog/a": b"x"}), "unsafe deployment owner",
                    owner=value,
                )

    def test_what_git_writes_to_stderr(self) -> None:
        for command, pattern in (("clone", "git clone failed"), ("push", "gave up")):
            for value in HOSTILE:
                with self.subTest(command=command, value=value):

                    def git(arguments, cwd, environment, command=command, text=value):
                        if arguments[0] == command:
                            return subprocess.CompletedProcess(arguments, 1, "", text)
                        return run_git(arguments, cwd, environment)

                    self.message(
                        self.bundle({"blog/index.html": b"new"}), pattern, git=git
                    )

    def test_what_the_command_line_prints(self) -> None:
        for value in HOSTILE:
            # A bad run number, then a system error that quotes a file name.
            unreadable = self.root / f"input {value}"
            (unreadable / "content").mkdir(parents=True)
            for number, folder, pattern in (
                (value, unreadable, "not a run number"),
                ("7", unreadable, "No such file"),
            ):
                with self.subTest(value=value, pattern=pattern):
                    result = subprocess.run(
                        [sys.executable, "-I",
                         str(SCRIPTS / "deploy_forme_pages.py"),
                         "--input-dir", str(folder), "--owner", "blog",
                         "--allow", "blog/", "--remote", self.remote],
                        cwd=self.root, capture_output=True, check=False,
                        env={
                            **ENVIRONMENT, "GITHUB_ACTOR": "bot",
                            "GITHUB_RUN_NUMBER": number,
                            "GITHUB_WORKFLOW_REF": f"{WORKFLOW}@refs/heads/main",
                        },
                    )
                    self.assertEqual(result.returncode, 1)
                    said = result.stderr.decode("utf-8")
                    self.assertIn(pattern, said)
                    self.assertTrue(said.endswith("\n"))
                    self.harmless(said[:-1])


class CommandLineTests(Fixture):
    def test_runs_isolated_as_the_workflow_does(self) -> None:
        folder = self.bundle({"blog/index.html": b"cli"})
        subprocess.run(
            [sys.executable, "-I", str(SCRIPTS / "deploy_forme_pages.py"),
             "--input-dir", str(folder), "--owner", "blog", "--allow", "blog/",
             "--remote", self.remote],
            cwd=self.root, check=True, capture_output=True,
            env={
                **ENVIRONMENT, "GITHUB_ACTOR": "bot", "GITHUB_RUN_NUMBER": "7",
                "GITHUB_WORKFLOW_REF": f"{WORKFLOW}@refs/heads/main",
            },
        )
        self.assertEqual(self.branch()["blog/index.html"], "cli")
        record = json.loads(self.branch()[ORDER])
        self.assertEqual((record["workflow"], record["runNumber"]), (WORKFLOW, 7))

    def test_a_missing_or_bad_run_number_fails(self) -> None:
        folder = self.bundle({"blog/index.html": b"cli"})
        arguments = [
            "--input-dir", str(folder), "--owner", "blog", "--allow", "blog/",
            "--remote", self.remote,
        ]
        base = {
            **ENVIRONMENT, "GITHUB_ACTOR": "bot",
            "GITHUB_WORKFLOW_REF": f"{WORKFLOW}@refs/heads/main",
        }
        before = self.tip()
        for extra in ({}, {"GITHUB_RUN_NUMBER": "0"}, {"GITHUB_RUN_NUMBER": "x"}):
            with self.subTest(extra=extra):
                self.assertEqual(main(arguments, {**base, **extra}), 1)
        self.assertEqual(self.tip(), before)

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
                # No expression is spliced into the command line.
                self.assertNotIn("${{", publisher.split("run:", 1)[1])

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
