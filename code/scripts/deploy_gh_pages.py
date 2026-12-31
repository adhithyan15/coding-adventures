#!/usr/bin/env python3
"""Publish a built site into one directory of the ``gh-pages`` branch.

Why this file exists
====================

The repository serves many sites from one branch, one directory each:

    gh-pages/
      .nojekyll
      arithmetic/            <- Deploy Arithmetic Visualizer
      human-languages/books/ <- Human Languages Books
      mosaic/                <- Deploy Mosaic Docs
      ...

Publishing needs a token that can write to the repository. That job was done by
a third-party action, so somebody else's program sat next to the token and the
files users load. This file does the same job with nothing but ``git`` and the
Python standard library, and can be read in one sitting.

What it does
============

::

    shallow clone gh-pages  ->  copy the built files into DESTINATION
         ->  commit "deploy: <sha>"  ->  push

Files already on the branch are kept. A file with the same name is replaced; a
file the new build no longer produces stays where it is (what the workflows
asked for before, with ``keep_files: true``).

Two deploys at once
===================

The workflows take turns through the ``gh-pages-deployment`` concurrency group.
A push can still be refused, for instance when a writer outside that group got
there first. Then the branch has moved, and:

* we fetch the new tip, reset to it, copy our files again and push again, so
  the other writer's files and ours both survive;
* unless the other writer changed *our* directory. Two builds of one site
  cannot be merged, and an older one must not win by arriving second, so we
  stop and fail the job.

A push that fails while the branch has not moved (a network blip) is simply
tried again, a few times.

What git must not do for us
===========================

The built files are data. Hooks are switched off for every command, ignore
rules do not hide files (``add --force``), and attributes do not rewrite them
(``.git/info/attributes`` outranks any ``.gitattributes``).

The token
=========

It arrives in ``GH_TOKEN``. It is handed to ``git`` as an HTTP header through
``GIT_CONFIG_*`` environment variables, set only for the three commands that
talk to the server (clone, fetch, push) and scoped to that server's URL. So it
is never in a URL, a command line, a ``.git/config`` file or a log line.

The commit message is read back later: ``check_human_language_book_publication
.py`` expects exactly ``deploy: <40 hex digits>``.

What reaches the log
====================

File names from the build or the branch, ``git``'s error output, and system
errors that quote a file name are not ours, and could spell a workflow command.
Each goes through ``ci_log.log_value`` before it is part of a message.
"""

from __future__ import annotations

import argparse
import base64
import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

# ``python3 -I`` leaves the script's own directory off the import path. Add just
# that directory, which holds reviewed code, to share the log escaping.
sys.path.append(str(Path(__file__).resolve().parent))

from ci_log import log_value

BRANCH = "gh-pages"
ATTEMPTS = 5

#: Settings every git command gets: no hooks, no line-ending conversion.
SETTINGS = (
    ("core.hooksPath", os.devnull),
    ("core.autocrlf", "false"),
    ("core.attributesFile", os.devnull),
)
#: Written to ``.git/info/attributes``: publish bytes exactly as built.
ATTRIBUTES = "* -text -filter -diff -ident -working-tree-encoding\n"

#: ``run_git(arguments, cwd, environment)``. Injected so tests can make another
#: writer push at exactly the wrong moment without patching anything.
GitRunner = Callable[
    [Sequence[str], Path, Mapping[str, str]], "subprocess.CompletedProcess[str]"
]


class DeployError(Exception):
    """The site was not published."""


def run_git(
    arguments: Sequence[str], cwd: Path, environment: Mapping[str, str]
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", *arguments],
        cwd=cwd,
        env=dict(environment),
        capture_output=True,
        text=True,
        check=False,
    )


@dataclass(frozen=True)
class Author:
    name: str
    email: str


def git_environment(base: Mapping[str, str]) -> dict[str, str]:
    """A quiet, predictable environment for ``git``.

    Every inherited ``GIT_*`` variable is dropped (``GIT_TRACE_CURL`` would log
    the header, ``GIT_DIR`` would redirect us), ``GH_TOKEN`` is removed because
    most commands have no business with it, and the machine's own git settings
    are ignored.
    """
    environment = {
        key: value
        for key, value in base.items()
        if not key.startswith("GIT_") and key not in {"GH_TOKEN", "GITHUB_TOKEN"}
    }
    environment["GIT_CONFIG_NOSYSTEM"] = "1"
    environment["GIT_CONFIG_GLOBAL"] = os.devnull
    environment["GIT_TERMINAL_PROMPT"] = "0"
    for key, value in SETTINGS:
        add_setting(environment, key, value)
    return environment


def add_setting(environment: dict[str, str], key: str, value: str) -> None:
    """Append one git setting through ``GIT_CONFIG_*``."""
    index = int(environment.get("GIT_CONFIG_COUNT", "0"))
    environment[f"GIT_CONFIG_KEY_{index}"] = key
    environment[f"GIT_CONFIG_VALUE_{index}"] = value
    environment["GIT_CONFIG_COUNT"] = str(index + 1)


def authorised(
    environment: Mapping[str, str], remote: str, token: str | None
) -> dict[str, str]:
    """``environment`` plus the token, for one command that talks to ``remote``.

    A local path or ``file://`` remote (the tests) takes no header at all.
    """
    result = dict(environment)
    if not token or not remote.startswith("https://"):
        return result
    host = remote.split("/", 3)[2]
    basic = base64.b64encode(f"x-access-token:{token}".encode()).decode()
    add_setting(
        result, f"http.https://{host}/.extraheader", f"AUTHORIZATION: basic {basic}"
    )
    return result


def destination_path(text: str) -> PurePosixPath:
    """Accept ``a`` or ``a/b``; refuse anything that could leave the branch.

    The empty destination (the branch root) is refused too: the root belongs to
    other publishers.
    """
    parts = text.split("/")
    if "\\" in text or any(
        part in {"", ".", ".."} or part.lower() == ".git" for part in parts
    ):
        raise DeployError(f"unsafe destination directory: {log_value(text)}")
    return PurePosixPath(*parts)


def files_to_publish(publish_dir: Path) -> list[Path]:
    """Relative paths of every file to publish.

    ``.git`` directories and a top-level ``.github`` are left out. Symbolic
    links are refused, because following one could publish any file on the
    machine. This protects someone running the script directly on a build
    directory. It does not see links in a split workflow: the artifact upload
    there has most likely already replaced them with what they point at.
    (Links already committed on ``gh-pages`` are checked in ``copy_site``.)
    """
    if publish_dir.is_symlink() or not publish_dir.is_dir():
        raise DeployError(
            f"publish directory does not exist: {log_value(str(publish_dir))}"
        )
    found: list[Path] = []
    for folder, directories, files in os.walk(publish_dir):
        here = Path(folder)
        directories[:] = sorted(
            name
            for name in directories
            if name != ".git" and not (here == publish_dir and name == ".github")
        )
        for name in [*directories, *files]:
            if (here / name).is_symlink():
                raise DeployError(
                    f"refusing a symbolic link: {log_value(str(here / name))}"
                )
        found += [
            (here / name).relative_to(publish_dir)
            for name in sorted(files)
            if name != ".git"
        ]
    if not found:
        raise DeployError(f"nothing to publish in {log_value(str(publish_dir))}")
    return found


def copy_site(
    publish_dir: Path,
    files: Sequence[Path],
    checkout: Path,
    destination: PurePosixPath,
) -> None:
    """Copy ``files`` under ``checkout/destination``, keeping what is there."""
    for relative in files:
        target = checkout
        # Walk down one name at a time: a symbolic link already committed on
        # the branch must not carry a write outside the checkout.
        for part in (*destination.parts, *relative.parts):
            target = target / part
            if target.is_symlink():
                raise DeployError(
                    f"symbolic link on {BRANCH}: {log_value(target.name)}"
                )
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(publish_dir / relative, target)
    # Without this marker GitHub's Jekyll pass drops names starting with "_".
    marker = checkout / ".nojekyll"
    if not marker.exists() and not marker.is_symlink():
        marker.touch()


def deploy(
    *,
    publish_dir: Path,
    destination: str,
    remote: str,
    revision: str,
    author: Author,
    environment: Mapping[str, str],
    token: str | None,
    work_root: Path,
    git: GitRunner = run_git,
    sleep: Callable[[float], None] = time.sleep,
    log: Callable[[str], None] = print,
) -> bool:
    """Publish; return ``False`` when the branch already had these files."""
    target = destination_path(destination)
    files = files_to_publish(publish_dir)
    quiet = git_environment(environment)
    networked = authorised(quiet, remote, token)
    checkout = work_root / BRANCH

    def call(*arguments: str, cwd: Path = checkout, online: bool = False) -> str:
        result = git(arguments, cwd, networked if online else quiet)
        if result.returncode != 0:
            raise DeployError(
                f"git {arguments[0]} failed: {log_value(result.stderr.strip())}"
            )
        return result.stdout.strip()

    call(
        "clone",
        "--quiet",
        "--depth=1",
        "--single-branch",
        "--no-tags",
        "--no-checkout",
        "--branch",
        BRANCH,
        "--",
        remote,
        str(checkout),
        cwd=work_root,
        online=True,
    )
    # Before any file is written to disk, so the checkout is exact too.
    info = checkout / ".git" / "info"
    info.mkdir(exist_ok=True)
    (info / "attributes").write_text(ATTRIBUTES, encoding="utf-8")
    call("reset", "--quiet", "--hard")

    base = ours = ""  # ``ours`` is empty until our commit sits on ``base``
    for attempt in range(1, ATTEMPTS + 1):
        if not ours:
            base = call("rev-parse", "HEAD")
            copy_site(publish_dir, files, checkout, target)
            call("add", "--all", "--force")
            if not call("status", "--porcelain"):
                log(
                    f"{log_value(destination)}: already up to date, "
                    "nothing to publish"
                )
                return False
            call(
                "-c",
                f"user.name={author.name}",
                "-c",
                f"user.email={author.email}",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "--message",
                f"deploy: {revision}",
            )
            ours = call("rev-parse", "HEAD")
        push = git(
            ("push", "--quiet", "origin", f"HEAD:refs/heads/{BRANCH}"),
            checkout,
            networked,
        )
        if push.returncode == 0:
            log(f"{log_value(destination)}: published to {BRANCH} as {ours}")
            return True

        # Refused or broken off. Ask the server where the branch is now; if
        # even that fails, just try the same push again.
        fetch = git(
            ("fetch", "--quiet", "--depth=1", "--no-tags", "origin", BRANCH),
            checkout,
            networked,
        )
        tip = call("rev-parse", "FETCH_HEAD") if fetch.returncode == 0 else ""
        if tip == ours:  # the push landed although git reported an error
            log(f"{log_value(destination)}: published to {BRANCH} as {ours}")
            return True
        if tip and tip != base:  # somebody else moved the branch
            if call("ls-tree", base, "--", str(target)) != call(
                "ls-tree", tip, "--", str(target)
            ):
                raise DeployError(
                    f"another deploy changed {log_value(f'{destination}/')} on {BRANCH}; "
                    "not overwriting it"
                )
            call("reset", "--quiet", "--hard", tip)
            call("clean", "--quiet", "-ffdx")
            ours = ""
        if attempt < ATTEMPTS:
            log(f"push failed; retrying (attempt {attempt} of {ATTEMPTS})")
            sleep(2**attempt)
    raise DeployError(
        f"gave up after {ATTEMPTS} failed pushes: "
        f"{log_value(push.stderr.strip())}"
    )


def main(
    argv: Sequence[str] | None = None,
    environment: Mapping[str, str] | None = None,
) -> int:
    environment = os.environ if environment is None else environment
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--publish-dir", type=Path, required=True)
    parser.add_argument("--destination-dir", required=True)
    parser.add_argument("--remote", help="default: this workflow's repository")
    args = parser.parse_args(argv)
    try:
        token = environment.get("GH_TOKEN")
        remote = args.remote
        if remote is None:
            if not token:
                raise DeployError("GH_TOKEN is not set")
            remote = "{}/{}.git".format(
                environment["GITHUB_SERVER_URL"], environment["GITHUB_REPOSITORY"]
            )
        actor = environment["GITHUB_ACTOR"]
        with tempfile.TemporaryDirectory(prefix="gh-pages-") as work:
            deploy(
                publish_dir=args.publish_dir.absolute(),
                destination=args.destination_dir,
                remote=remote,
                revision=environment["GITHUB_SHA"],
                author=Author(actor, f"{actor}@users.noreply.github.com"),
                environment=environment,
                token=token,
                work_root=Path(work),
            )
    except KeyError as error:
        print(
            f"Pages deploy failed: {log_value(error.args[0])} is not set",
            file=sys.stderr,
        )
        return 1
    except DeployError as error:
        # Already safe: every outside value in it went through log_value.
        print(f"Pages deploy failed: {error}", file=sys.stderr)
        return 1
    except OSError as error:
        # Python's own text, which quotes file names.
        print(f"Pages deploy failed: {log_value(str(error))}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
