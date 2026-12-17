"""
gitexec.py -- the build tool's one way to start git
=====================================================

Why one door
------------

A repository's own configuration file, ``.git/config``, can name programs
for git to run while it only *reads*::

    diff.external, diff.<driver>.command   an external diff program
    diff.<driver>.textconv                  a filter run on each file's
                                            content (also by "diff -G")
    core.fsmonitor                          a file-system monitor program
    remote.<name>.uploadpack, core.sshCommand, credential helpers,
    core.alternateRefsCommand               run by a fetch; a partial clone
                                            fetches a missing object on
                                            demand during a diff

An earlier build step with write access to the checkout could plant any of
these, and the build tool's next ``git diff`` would run it with the build
tool's authority (issues #21793 and #21847). This module closes those doors
for every git command the build tool runs, so no call site can forget.

How
---

Every command gets, before the subcommand::

    --no-pager
    --work-tree=.                     the command's directory is the work
                                      tree: core.worktree in the repository's
                                      config cannot move it to a parent, which
                                      would make every path a subdirectory
                                      path and empty every answer (callers
                                      always pass the repository root)
    -c core.fsmonitor=false           no file-system monitor program
    -c core.hooksPath=/dev/null       no hooks
    -c diff.submodule=short           a submodule diff never starts a child
                                      "git diff" inside the submodule, which
                                      would not inherit --no-ext-diff and
                                      would read the submodule's own config
    -c core.alternateRefsCommand=     blanked fetch-time programs: a second
    -c credential.helper=             layer, should a fetch ever get through
    -c core.askPass=
    -c core.commitGraph=false         a planted .git/objects/info/commit-graph
                                      cannot swap the root tree (or the
                                      parents) git uses for a commit, which
                                      would make the diff between two commit
                                      ids list fewer files
    -c advice.graftFileDeprecated=false
                                      GIT_GRAFT_FILE (below) makes git print
                                      a deprecation hint on every call

Command-line ``-c`` settings take precedence over every configuration file,
so the repository cannot turn them back on; they also reach the child
processes git starts (through ``GIT_CONFIG_PARAMETERS``). A diff also gets,
right after ``diff``::

    --no-ext-diff --no-textconv     no external diff, no content filter
    --submodule=short               no child diff inside a submodule
    --ignore-submodules=none        .gitmodules "ignore = all" or
                                    diff.ignoreSubmodules cannot hide a
                                    changed submodule from the change list
    --no-color --text               color.diff=always or a "-diff" / binary
                                    attribute cannot turn a patch into text
                                    the caller reads as "no changed lines"
    --no-relative                   diff.relative cannot cut the change
                                    list down to the current subdirectory
    --inter-hunk-context=0          diff.interHunkContext cannot fuse nearby
                                    hunks, which would turn the unchanged
                                    lines between them into context a hunk
                                    classifier reads as the hunk's toolchain

The environment is the inherited one, overridden by::

    GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
    GIT_ALLOW_PROTOCOL=        (empty) no transport at all, which also stops
                               older gits; repository config cannot widen it
    GIT_TERMINAL_PROMPT=0      never wait for a password
    GIT_OPTIONAL_LOCKS=0       do not write the index while reading
    GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
    GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
                               which would move the merge base forward and
                               hide committed changes from the change list
    GIT_TEST_COMMIT_GRAPH=0    an inherited truthy value would turn the
                               commit-graph back on over core.commitGraph

These cover what repository configuration and info files can do. They are
not a defence against someone who can rewrite ``.git`` outright: refs,
packed-refs and loose objects (git does not re-hash an object it reads) can
make any diff say less. What stays true even then is that git starts no
program and fetches nothing.

No fetch at all, not even over https. A fetch's destination is chosen by
the repository (``remote.<name>.url``, ``url.<base>.insteadOf``), and its
``http.*`` keys steer the https session: ``http.cookieFile`` with
``http.saveCookies`` overwrites any file the build tool can write, and
``http.curloptResolve`` with ``http.sslVerify=false`` sends the operator's
own credentials to another host. A partial clone must therefore already
hold the blobs a patch diff needs (CI's detect job fetches them first). When
a blob is missing the diff fails, and every caller falls back to building
more, never less.

The user's own system and global configuration are still read: they belong
to whoever runs the build tool (for example ``safe.directory``), not to the
repository being built.

Diffs go only through ``diff_commits``, never ``run_git``: a diff against
the working tree or the index runs ``filter.<driver>.clean`` for files
whose cached stat looks stale, and no ``-c`` setting can blank every driver
name. ``diff_commits`` resolves each side to a commit id first (``git
rev-parse --verify --end-of-options <rev>^{commit}``), takes the merge base
itself when asked, and passes git exactly two object ids, so no spelling of
a revision or option can turn it into a working-tree diff. Its options come
from a fixed list. Standard input is closed, so a configuration
include of ``/dev/stdin`` cannot read the build tool's input.

Example::

    git_args("diff", "--name-only", "a...b")
    -> ["--no-pager", "--work-tree=.", "-c", "core.fsmonitor=false", ...,
        "diff", "--no-ext-diff", "--no-textconv", "--submodule=short",
        "--ignore-submodules=none", "--no-color", "--text", "--no-relative",
        "--inter-hunk-context=0", "--name-only", "a...b"]
"""

from __future__ import annotations

import os
import re
import subprocess
from pathlib import Path

# The empty hooks directory. Git for Windows maps this spelling to NUL, so
# one spelling serves every platform.
_NULL_DEVICE = "/dev/null"

GLOBAL_ARGS: tuple[str, ...] = (
    "--no-pager",
    "--work-tree=.",
    "-c",
    "core.fsmonitor=false",
    "-c",
    f"core.hooksPath={_NULL_DEVICE}",
    "-c",
    "diff.submodule=short",
    "-c",
    "core.alternateRefsCommand=",
    "-c",
    "credential.helper=",
    "-c",
    "core.askPass=",
    "-c",
    "core.commitGraph=false",
    "-c",
    "advice.graftFileDeprecated=false",
)

DIFF_ARGS: tuple[str, ...] = (
    "--no-ext-diff",
    "--no-textconv",
    "--submodule=short",
    "--ignore-submodules=none",
    "--no-color",
    "--text",
    "--no-relative",
    "--inter-hunk-context=0",
)

HARDENED_ENV: dict[str, str] = {
    "GIT_NO_LAZY_FETCH": "1",
    "GIT_ALLOW_PROTOCOL": "",
    "GIT_TERMINAL_PROMPT": "0",
    "GIT_OPTIONAL_LOCKS": "0",
    "GIT_NO_REPLACE_OBJECTS": "1",
    "GIT_GRAFT_FILE": _NULL_DEVICE,
    "GIT_TEST_COMMIT_GRAPH": "0",
}


def git_args(subcommand: str, *args: str) -> list[str]:
    """Return git's full argument list (without the program name)."""
    out = [*GLOBAL_ARGS, subcommand]
    if subcommand == "diff":
        out.extend(DIFF_ARGS)
    out.extend(args)
    return out


def git_env() -> dict[str, str]:
    """Return the inherited environment overridden by the hardening."""
    env = dict(os.environ)
    env.update(HARDENED_ENV)
    return env


# The only subcommands run_git runs: they read refs and objects, never the
# working tree or the index, so no clean filter or fsmonitor can run.
# Anything else (status, ls-files, diff) needs its own reviewed entry point.
_OBJECT_ONLY_SUBCOMMANDS = frozenset({"rev-parse", "merge-base"})

# The only options diff_commits passes on. Anything else could take a
# separate value (-G x, -O file, --output file) and change how git reads
# the arguments after it.
_DIFF_OPTIONS = frozenset({"--no-renames", "--name-only", "--name-status", "-z"})
_UNIFIED = re.compile(r"--unified=[0-9]{1,4}")
_OBJECT_ID = re.compile(r"[0-9a-f]{40}|[0-9a-f]{64}")


def _resolve_commit(cwd: Path, revision: str, timeout: float | None) -> str | None:
    """Return the commit id ``revision`` names, or None.

    ``^{commit}`` refuses anything but a commit, and, appended to every
    revision, already keeps one spelled like an option ("-G",
    "--default=HEAD") from matching an option on git 2.43.
    ``--end-of-options`` is a second layer for gits that parse options
    differently; no test can isolate it while the suffix is there.
    """
    result = run_git(
        cwd,
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        f"{revision}^{{commit}}",
        timeout=timeout,
        text=True,
    )
    oid = result.stdout.strip()
    if result.returncode != 0 or not _OBJECT_ID.fullmatch(oid):
        return None
    return oid


def diff_commits(
    cwd: Path,
    base: str,
    head: str,
    *options: str,
    paths: tuple[str, ...] = (),
    merge_base: bool = True,
    timeout: float | None = None,
    text: bool = False,
) -> subprocess.CompletedProcess:
    """Diff two commits, from ``base`` (or its merge base with ``head``).

    ``merge_base=True`` is ``git diff base...head``; False is ``git diff
    base head``. Each side is resolved to a commit id before the diff runs,
    so git sees ``diff <options> <id> <id> -- <paths>`` and nothing else.
    When a side does not resolve, the result is a failed process (exit
    code 128) and no diff runs. Options outside the fixed list raise
    ``ValueError``.

        diff_commits(root, "origin/main", "HEAD", "--name-only", "-z")
        -> git ... diff ... --name-only -z <merge-base id> <HEAD id> --
    """
    for option in options:
        if option not in _DIFF_OPTIONS and not _UNIFIED.fullmatch(option):
            raise ValueError(f"diff_commits: option {option!r} is not allowed")
    base_id = _resolve_commit(cwd, base, timeout)
    head_id = _resolve_commit(cwd, head, timeout)
    if base_id is None or head_id is None:
        return subprocess.CompletedProcess(
            [], 128, "" if text else b"", "unresolved revision"
        )
    if merge_base:
        found = run_git(cwd, "merge-base", base_id, head_id, timeout=timeout, text=True)
        base_id = found.stdout.strip()
        if found.returncode != 0 or not _OBJECT_ID.fullmatch(base_id):
            return subprocess.CompletedProcess(
                [], 128, "" if text else b"", "no merge base"
            )
    return _run(
        cwd,
        "diff",
        *options,
        base_id,
        head_id,
        "--",
        *paths,
        timeout=timeout,
        text=text,
    )


def run_git(
    cwd: Path,
    subcommand: str,
    *args: str,
    timeout: float | None = None,
    text: bool = False,
) -> subprocess.CompletedProcess:
    """Run one hardened git command in ``cwd`` and capture its output.

    Only ``rev-parse`` and ``merge-base`` are allowed; any other
    subcommand raises ``ValueError`` (diffs use diff_commits). Raises
    ``FileNotFoundError`` when git is not installed and
    ``subprocess.TimeoutExpired`` when ``timeout`` passes, exactly as
    ``subprocess.run`` does; callers decide how to fall back.
    """
    if subcommand not in _OBJECT_ONLY_SUBCOMMANDS:
        raise ValueError(
            f"run_git: {subcommand!r} is not allowed; diffs use diff_commits"
        )
    return _run(cwd, subcommand, *args, timeout=timeout, text=text)


def _run(
    cwd: Path,
    subcommand: str,
    *args: str,
    timeout: float | None,
    text: bool,
) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["git", *git_args(subcommand, *args)],
        cwd=cwd,
        env=git_env(),
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=text,
        timeout=timeout,
        check=False,
    )
