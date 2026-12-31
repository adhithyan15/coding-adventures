"""deploy_gh_pages.py against a real bare repository on disk.

No network, and nothing is patched: the "server" is a bare repository reached
through ``file://``, and the one moment a test needs to control (another writer
pushing between our commit and our push) is reached by passing ``deploy`` a git
runner that does that first.
"""

from __future__ import annotations

import os
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = runpy.run_path(
    str(Path(__file__).resolve().parents[1] / "deploy_gh_pages.py")
)
deploy = SCRIPT["deploy"]
main = SCRIPT["main"]
run_git = SCRIPT["run_git"]
authorised = SCRIPT["authorised"]
git_environment = SCRIPT["git_environment"]
Author = SCRIPT["Author"]
DeployError = SCRIPT["DeployError"]

SHA = "a" * 40
ENVIRONMENT = git_environment({"PATH": os.environ.get("PATH", os.defpath)})


class Server:
    """A bare repository with a ``gh-pages`` branch, and a way to write to it."""

    def __init__(self, root: Path) -> None:
        self.root = root
        self.bare = root / "server.git"
        self.url = self.bare.as_uri()
        self.writers = 0
        self.git(root, "init", "--quiet", "--bare", "-b", "gh-pages", str(self.bare))
        self.push({"other/index.html": "sibling", "site/old.js": "old"}, "seed")

    def git(self, cwd: Path, *arguments: str) -> str:
        result = run_git(arguments, cwd, ENVIRONMENT)
        if result.returncode:
            raise AssertionError(result.stderr)
        return result.stdout

    def push(self, files: dict[str, str], message: str) -> None:
        """Commit ``files`` as some other writer and push them."""
        self.writers += 1
        work = self.root / f"writer-{self.writers}"
        self.git(self.root, "clone", "--quiet", self.url, str(work))
        for name, text in files.items():
            path = work / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        self.git(work, "add", "--all")
        self.git(
            work,
            *("-c", "user.name=w", "-c", "user.email=w@example.invalid"),
            *("commit", "--quiet", "-m", message),
        )
        self.git(work, "push", "--quiet", "origin", "HEAD:gh-pages")

    def files(self) -> list[str]:
        out = self.git(self.bare, "ls-tree", "-r", "--name-only", "gh-pages")
        return out.split()

    def read(self, name: str) -> str:
        return self.git(self.bare, "show", f"gh-pages:{name}")

    def head(self, form: str = "%H") -> str:
        return self.git(self.bare, "log", "-1", f"--format={form}", "gh-pages").strip()


class DeployTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.server = Server(self.root)
        self.site = self.root / "dist"
        self.write("index.html", "new")
        self.sleeps: list[float] = []
        self.runs = 0

    def write(self, name: str, text: str) -> None:
        path = self.site / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def publish(self, destination: str = "site", **options: object) -> bool:
        self.runs += 1
        work = self.root / f"work-{self.runs}"
        work.mkdir()
        return deploy(
            publish_dir=self.site,
            destination=destination,
            remote=self.server.url,
            revision=SHA,
            author=Author("octo", "octo@users.noreply.github.com"),
            environment=ENVIRONMENT,
            token="secret-token",
            work_root=work,
            sleep=self.sleeps.append,
            log=lambda _line: None,
            **options,
        )

    def racing(self, *rivals: dict[str, str]):
        """A git runner that lets each rival push just before one of ours."""
        pending = list(rivals)

        def git(arguments, cwd, environment):
            if arguments[0] == "push" and pending:
                self.server.push(pending.pop(0), "rival")
            return run_git(arguments, cwd, environment)

        return git

    def test_copies_into_the_destination_and_keeps_everything_else(self) -> None:
        self.write("assets/_chunk.js", "c")
        self.write(".well-known/a", "w")
        self.assertTrue(self.publish())
        self.assertEqual(
            self.server.files(),
            [
                ".nojekyll",
                "other/index.html",
                "site/.well-known/a",
                "site/assets/_chunk.js",
                "site/index.html",
                "site/old.js",
            ],
        )
        self.assertEqual(self.server.read("site/index.html"), "new")

    def test_commit_message_and_author_match_what_was_published_before(self) -> None:
        self.publish()
        self.assertEqual(
            self.server.head("%s|%an|%ae"),
            f"deploy: {SHA}|octo|octo@users.noreply.github.com",
        )

    def test_nested_destination(self) -> None:
        self.publish("human-languages/books")
        self.assertIn("human-languages/books/index.html", self.server.files())

    def test_github_directory_and_git_metadata_are_not_published(self) -> None:
        self.write(".github/x.yml", "x")
        self.write("nested/.git/config", "x")
        self.publish()
        self.assertFalse([f for f in self.server.files() if "x.yml" in f or "config" in f])

    def test_unchanged_files_make_no_commit(self) -> None:
        self.publish()
        before = self.server.head()
        self.assertFalse(self.publish())
        self.assertEqual(self.server.head(), before)

    def test_a_moved_branch_is_retried_and_both_writers_survive(self) -> None:
        rivals = ({"rival-a/a": "a"}, {"rival-b/b": "b"})
        self.assertTrue(self.publish(git=self.racing(*rivals)))
        files = self.server.files()
        for name in ("rival-a/a", "rival-b/b", "site/index.html", "site/old.js"):
            self.assertIn(name, files)
        self.assertEqual(self.sleeps, [2, 4])

    def test_a_rival_in_the_same_directory_is_not_overwritten(self) -> None:
        with self.assertRaisesRegex(DeployError, "another deploy changed 'site/'"):
            self.publish(git=self.racing({"site/index.html": "newer"}))
        self.assertEqual(self.server.read("site/index.html"), "newer")

    def test_retries_are_bounded(self) -> None:
        rivals = [{f"r{number}/f": "x"} for number in range(5)]
        with self.assertRaisesRegex(DeployError, "gave up"):
            self.publish(git=self.racing(*rivals))
        self.assertEqual(self.sleeps, [2, 4, 8, 16])

    def failing_pushes(self, count: int, *, land: bool = False):
        """A runner whose first ``count`` pushes report failure."""
        left = [count]

        def git(arguments, cwd, environment):
            if arguments[0] == "push" and left[0]:
                left[0] -= 1
                if land:  # it arrived, but the answer was lost
                    run_git(arguments, cwd, environment)
                return subprocess.CompletedProcess([], 1, "", "connection reset")
            return run_git(arguments, cwd, environment)

        return git

    def test_a_transient_push_failure_is_retried(self) -> None:
        self.assertTrue(self.publish(git=self.failing_pushes(2)))
        self.assertEqual(self.sleeps, [2, 4])
        self.assertEqual(self.server.read("site/index.html"), "new")

    def test_a_lasting_refusal_stops_without_a_final_sleep(self) -> None:
        with self.assertRaisesRegex(DeployError, "gave up.*connection reset"):
            self.publish(git=self.failing_pushes(5))
        self.assertEqual(self.sleeps, [2, 4, 8, 16])

    def test_a_push_that_landed_despite_an_error_is_success(self) -> None:
        self.assertTrue(self.publish(git=self.failing_pushes(1, land=True)))
        self.assertEqual(self.sleeps, [])

    def blob(self, name: str) -> bytes:
        """The published bytes, with no newline translation."""
        return subprocess.run(
            ["git", "show", f"gh-pages:{name}"],
            cwd=self.server.bare,
            env=ENVIRONMENT,
            capture_output=True,
            check=True,
        ).stdout

    def test_ignore_and_attribute_files_neither_drop_nor_rewrite(self) -> None:
        self.server.push({".gitattributes": "* text eol=lf\n"}, "attributes")
        self.write(".gitignore", "*.map\n")
        self.write(".gitattributes", "*.txt text eol=lf\n")
        self.write("app.js.map", "{}")
        (self.site / "crlf.txt").write_bytes(b"a\r\nb\r\n")
        self.publish()
        self.assertIn("site/app.js.map", self.server.files())
        self.assertEqual(self.blob("site/crlf.txt"), b"a\r\nb\r\n")

    def test_every_git_command_runs_without_hooks(self) -> None:
        def spy(arguments, cwd, environment):
            count = int(environment["GIT_CONFIG_COUNT"])
            settings = {
                environment[f"GIT_CONFIG_KEY_{n}"]: environment[f"GIT_CONFIG_VALUE_{n}"]
                for n in range(count)
            }
            self.assertEqual(settings["core.hooksPath"], os.devnull, arguments)
            return run_git(arguments, cwd, environment)

        self.publish(git=spy)

    def test_only_network_commands_carry_the_token(self) -> None:
        seen: list[tuple[str, dict]] = []

        def spy(arguments, cwd, environment):
            seen.append((arguments[0], dict(environment)))
            self.assertNotIn("secret-token", " ".join(arguments))
            return run_git(arguments, cwd, environment)

        self.publish(git=spy)
        for _command, environment in seen:
            # A file:// remote gets no header; `authorised` is tested below.
            self.assertNotIn("secret-token", repr(environment))
        config = (self.root / "work-1/gh-pages/.git/config").read_text()
        self.assertNotIn("extraheader", config)

    def test_header_is_scoped_to_the_https_server(self) -> None:
        environment = authorised({}, "https://github.example/o/r.git", "t")
        self.assertEqual(environment["GIT_CONFIG_COUNT"], "1")
        self.assertEqual(
            environment["GIT_CONFIG_KEY_0"],
            "http.https://github.example/.extraheader",
        )
        # base64("x-access-token:t")
        self.assertEqual(
            environment["GIT_CONFIG_VALUE_0"],
            "AUTHORIZATION: basic eC1hY2Nlc3MtdG9rZW46dA==",
        )
        self.assertEqual(authorised({}, self.server.url, "t"), {})

    def test_environment_drops_the_token_and_inherited_git_settings(self) -> None:
        environment = git_environment(
            {"GH_TOKEN": "t", "GITHUB_TOKEN": "t", "GIT_TRACE_CURL": "1", "PATH": "p"}
        )
        self.assertNotIn("GH_TOKEN", environment)
        self.assertNotIn("GITHUB_TOKEN", environment)
        self.assertNotIn("GIT_TRACE_CURL", environment)
        self.assertEqual(environment["PATH"], "p")

    def test_unsafe_destinations_are_refused(self) -> None:
        for destination in ("", ".", "..", "/abs", "a/../..", "a//b", ".GIT", "a\\b"):
            with (
                self.subTest(destination=destination),
                self.assertRaisesRegex(DeployError, "unsafe destination"),
            ):
                self.publish(destination)

    def test_missing_or_empty_publish_directory_is_refused(self) -> None:
        (self.site / "index.html").unlink()
        with self.assertRaisesRegex(DeployError, "nothing to publish"):
            self.publish()
        self.site.rmdir()
        with self.assertRaisesRegex(DeployError, "does not exist"):
            self.publish()

    def test_symbolic_links_in_the_build_are_refused(self) -> None:
        (self.site / "leak").symlink_to("/etc/hostname")
        with self.assertRaisesRegex(DeployError, "symbolic link"):
            self.publish()

    def test_a_symbolic_link_on_the_branch_is_not_written_through(self) -> None:
        outside = self.root / "outside"
        outside.mkdir()
        work = self.root / "linker"
        self.server.git(self.root, "clone", "--quiet", self.server.url, str(work))
        (work / "linked").symlink_to(outside)
        self.server.git(work, "add", "--all")
        self.server.git(
            work,
            *("-c", "user.name=w", "-c", "user.email=w@example.invalid"),
            *("commit", "--quiet", "-m", "link"),
        )
        self.server.git(work, "push", "--quiet", "origin", "HEAD:gh-pages")
        with self.assertRaisesRegex(DeployError, "symbolic link on gh-pages"):
            self.publish("linked")
        self.assertEqual(list(outside.iterdir()), [])

    def test_command_line(self) -> None:
        environment = {**ENVIRONMENT, "GITHUB_ACTOR": "octo", "GITHUB_SHA": SHA}
        argv = ["--publish-dir", str(self.site), "--destination-dir", "site"]
        self.assertEqual(main([*argv, "--remote", self.server.url], environment), 0)
        self.assertEqual(self.server.read("site/index.html"), "new")
        # Without --remote a token is required.
        self.assertEqual(main(argv, environment), 1)
        # Missing workflow variables fail rather than guess.
        self.assertEqual(main([*argv, "--remote", self.server.url], ENVIRONMENT), 1)


#: Each tries to get a GitHub Actions command into the log. None holds a "/", so
#: each can also be part of one file name.
HOSTILE = (
    "\n::error::x",
    "\r::error::x",
    "\u2028::error::x",
    "\x85::error::x",
    "##[add-mask]zz",
    "###[add-mask]:::zz",
)


class LogInjectionTests(unittest.TestCase):
    """Untrusted text never becomes a log command, whatever message quotes it."""

    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.server = Server(self.root)
        self.runs = 0
        self.logged: list[str] = []

    def build(self, files: dict[str, str]) -> Path:
        self.runs += 1
        site = self.root / f"build-{self.runs}"
        site.mkdir()
        for name, text in files.items():
            (site / name).write_text(text)
        return site

    def publish(self, site: Path, destination: str = "site", **options) -> bool:
        self.runs += 1
        work = self.root / f"work-{self.runs}"
        work.mkdir()
        return deploy(
            publish_dir=site,
            destination=destination,
            remote=self.server.url,
            revision=SHA,
            author=Author("octo", "octo@users.noreply.github.com"),
            environment=ENVIRONMENT,
            token="secret-token",
            work_root=work,
            sleep=lambda _seconds: None,
            log=self.logged.append,
            **options,
        )

    def harmless(self, message: str) -> None:
        self.assertNotIn("##[", message)
        self.assertNotIn("::", message)
        self.assertEqual(len(message.splitlines()), 1, repr(message))

    def message(self, pattern: str, site: Path, *arguments, **options) -> None:
        with self.assertRaisesRegex(DeployError, pattern) as caught:
            self.publish(site, *arguments, **options)
        self.harmless(str(caught.exception))

    def test_an_unsafe_destination_and_a_missing_or_empty_build(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                site = self.build({"a": "x"})
                self.message("unsafe destination", site, f"../{value}")
                self.message("does not exist", self.root / f"gone {value}")
                empty = self.root / f"empty {value}"
                empty.mkdir()
                self.message("nothing to publish", empty)

    def test_a_symbolic_link_name_from_the_build(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                site = self.build({"a": "x"})
                (site / value).symlink_to("a")
                self.message("refusing a symbolic link", site)

    def test_a_symbolic_link_name_on_the_branch(self) -> None:
        work = self.root / "linker"
        self.server.git(self.root, "clone", "--quiet", self.server.url, str(work))
        for value in HOSTILE:
            (work / "site" / value).symlink_to("old.js")
        self.server.git(work, "add", "--all")
        self.server.git(
            work,
            *("-c", "user.name=w", "-c", "user.email=w@example.invalid"),
            *("commit", "--quiet", "-m", "links"),
        )
        self.server.git(work, "push", "--quiet", "origin", "HEAD:gh-pages")
        for value in HOSTILE:
            with self.subTest(value=value):
                self.message("symbolic link on gh-pages", self.build({value: "x"}))

    def test_a_destination_in_progress_and_refusal_messages(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):
                site = self.build({"a": value})
                self.logged.clear()
                self.assertTrue(self.publish(site, value))
                self.assertFalse(self.publish(site, value))
                self.assertEqual(len(self.logged), 2)
                for line in self.logged:
                    self.harmless(line)

                def rival(arguments, cwd, environment, name=value):
                    if arguments[0] == "push":
                        self.server.push({f"{name}/a": "rival"}, "rival")
                    return run_git(arguments, cwd, environment)

                self.message(
                    "another deploy changed",
                    self.build({"a": "newer"}),
                    value,
                    git=rival,
                )

    def test_a_publish_that_landed_despite_an_error(self) -> None:
        for value in HOSTILE:
            with self.subTest(value=value):

                def lost(arguments, cwd, environment):
                    result = run_git(arguments, cwd, environment)
                    if arguments[0] == "push":
                        return subprocess.CompletedProcess([], 1, "", "reset")
                    return result

                self.logged.clear()
                self.assertTrue(
                    self.publish(self.build({"a": "x"}), value, git=lost)
                )
                self.assertEqual(len(self.logged), 1)
                self.harmless(self.logged[0])

    def test_what_git_writes_to_stderr(self) -> None:
        for command, pattern in (("clone", "git clone failed"), ("push", "gave up")):
            for value in HOSTILE:
                with self.subTest(command=command, value=value):

                    def git(arguments, cwd, environment, command=command, text=value):
                        if arguments[0] == command:
                            return subprocess.CompletedProcess(arguments, 1, "", text)
                        return run_git(arguments, cwd, environment)

                    self.message(pattern, self.build({"a": "new"}), git=git)

    def test_what_the_command_line_prints(self) -> None:
        script = Path(__file__).resolve().parents[1] / "deploy_gh_pages.py"

        def stderr(site: Path) -> str:
            result = subprocess.run(
                [sys.executable, "-I", str(script),
                 "--publish-dir", str(site), "--destination-dir", "site",
                 "--remote", self.server.url],
                cwd=self.root, capture_output=True, check=False,
                env={**ENVIRONMENT, "GITHUB_ACTOR": "bot", "GITHUB_SHA": SHA},
            )
            self.assertEqual(result.returncode, 1)
            return result.stderr.decode("utf-8").removesuffix("\n")

        for value in HOSTILE:
            with self.subTest(value=value):
                # A system error that quotes a file name: the build has a file
                # where the branch has a directory.
                self.server.push({f"site/{value}/f": "x"}, "a directory")
                printed = stderr(self.build({value: "x"}))
                self.assertIn("Is a directory", printed)
                self.harmless(printed)
                # And one of the script's own messages.
                printed = stderr(self.root / f"gone {value}")
                self.assertIn("does not exist", printed)
                self.harmless(printed)


if __name__ == "__main__":
    unittest.main()
