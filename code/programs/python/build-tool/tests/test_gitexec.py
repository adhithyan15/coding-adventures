"""
Tests for gitexec.py -- the hardened door to git
==================================================

Issue #21847: the build tool's git commands must not run programs, or
fetch, because of the repository's own ``.git/config``. Each trap below is
planted in a real repository and points at a script that leaves a marker
file. A plain git command is the *negative control*: it must trip the trap,
proving the trap is live. Then the build tool's own entry points run, and
must not.

Test organization
-----------------

1. **Arguments and environment** -- the exact hardening, and that it wins
   over inherited variables.
2. **Ratchet** -- no source file but gitexec.py names "git" as a program.
3. **Planted programs** -- diff.external, textconv, fsmonitor.
4. **No fetch** -- a missing object behind a planted upload-pack, and an
   https remote pointed at a local listener with a cookie file aimed at a
   victim.
5. **Submodules** -- diff.submodule=diff would start an unhardened child.
6. **Fail closed** -- an unreadable ci.yml patch selects every toolchain.
7. **Which git, and with what environment** -- git is found only in
   absolute PATH entries, refused inside the repository (by spelling, by
   resolved path and by identity), and run with an environment built from
   nothing: a caller's GIT_DIR, GIT_WORK_TREE or GIT_INDEX_FILE cannot
   redirect a pass (issue #22382).
"""

from __future__ import annotations

import ast
import contextlib
import os
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import warnings
from pathlib import Path

from _harness import fail, skip

from build_tool import gitexec
from build_tool.ci_workflow import (
    _TOOLCHAIN_MARKERS,
    CI_WORKFLOW_PATH,
    _get_file_diff,
    analyze_ci_workflow_changes,
    analyze_ci_workflow_patch,
)
from build_tool.gitdiff import get_changed_files

SRC = Path(__file__).resolve().parent.parent / "src" / "build_tool"

# =========================================================================
# 1. Arguments and environment
# =========================================================================

GLOBAL = [
    "--no-pager",
    "--work-tree=.",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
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
]


def test_git_args_diff_gets_diff_hardening():
    assert gitexec.git_args("diff", "--name-only", "a...b", "--") == [
        *GLOBAL,
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--submodule=short",
        "--ignore-submodules=none",
        "--no-color",
        "--text",
        "--no-relative",
        "--inter-hunk-context=0",
        "--name-only",
        "a...b",
        "--",
    ]


def test_git_args_other_subcommands_get_global_hardening_only():
    assert gitexec.git_args("ls-files", "-z") == [*GLOBAL, "ls-files", "-z"]


def test_git_env_is_built_from_nothing(monkeypatch, tmp_path):
    # Issue #22382: nothing is inherited, so a caller's variables can neither
    # weaken the hardening nor redirect a pass.
    for key, value in {
        "GIT_ALLOW_PROTOCOL": "file:https:ext",
        "GIT_NO_LAZY_FETCH": "0",
        "GIT_TERMINAL_PROMPT": "1",
        "GIT_DIR": str(tmp_path / "elsewhere"),
        "GIT_WORK_TREE": str(tmp_path),
        "GIT_INDEX_FILE": str(tmp_path / "index"),
        "GIT_CONFIG_PARAMETERS": "'core.fsmonitor'='/tmp/x'",
        "GIT_EXEC_PATH": str(tmp_path),
    }.items():
        monkeypatch.setenv(key, value)
    repo = tmp_path / "repo"
    repo.mkdir()
    env = gitexec.git_env(repo)
    expected = {
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_PAGER": "cat",
        "LC_ALL": "C",
        "GIT_NO_LAZY_FETCH": "1",
        "GIT_ALLOW_PROTOCOL": "",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_OPTIONAL_LOCKS": "0",
        "GIT_NO_REPLACE_OBJECTS": "1",
        "GIT_GRAFT_FILE": "/dev/null",
        "GIT_TEST_COMMIT_GRAPH": "0",
        "GIT_CEILING_DIRECTORIES": os.path.realpath(tmp_path),
    }
    if sys.platform == "win32" and os.environ.get("SYSTEMROOT"):
        expected["SYSTEMROOT"] = os.environ["SYSTEMROOT"]
    assert env == expected


def test_git_env_refuses_what_has_no_ceiling(tmp_path):
    # A missing root cannot be resolved; a file-system root has nothing
    # above it to stop at. Either way: no environment, so no git.
    assert gitexec.git_env(tmp_path / "missing") is None
    assert gitexec.git_env(Path(os.path.abspath(os.sep))) is None


# =========================================================================
# 2. Ratchet: one door
# =========================================================================


# Files allowed to start a program: this module's door, and the executor,
# which runs each package's BUILD commands by design.
_LAUNCHERS = {"gitexec.py", "executor.py"}

# Names from ``subprocess`` that only describe a result or an error.
_SUBPROCESS_DATA = {
    "TimeoutExpired",
    "CalledProcessError",
    "CompletedProcess",
    "DEVNULL",
}

_OS_LAUNCH_PREFIXES = ("system", "popen", "exec", "spawn", "posix_spawn", "fork")

_LAUNCH_MODULES = {"subprocess", "os", "pty", "asyncio"}


def _is_dynamic_import(func: ast.expr) -> bool:
    """``__import__(...)`` or ``importlib.import_module(...)``."""
    if isinstance(func, ast.Name):
        return func.id == "__import__"
    return (
        isinstance(func, ast.Attribute)
        and func.attr == "import_module"
        and isinstance(func.value, ast.Name)
        and func.value.id == "importlib"
    )


def _is_launch_name(module: str, name: str) -> bool:
    """Whether ``module.name`` can start a program (``*`` always can)."""
    if name == "*":
        return True
    return (
        (module == "subprocess" and name not in _SUBPROCESS_DATA)
        or (module == "os" and name.startswith(_OS_LAUNCH_PREFIXES))
        or (module == "pty" and name == "spawn")
        or (module == "asyncio" and name.startswith("create_subprocess"))
    )


def _launch_sites(source: str) -> list[int]:
    """Line numbers where a source file could start a program.

    Flags, for the modules in ``_LAUNCH_MODULES``:

    * ``module.name`` and ``from module import name`` where ``name`` can
      start a program (``subprocess.run``, ``os.system``, ``os.exec*``,
      ``os.spawn*``, ``pty.spawn``, ``asyncio.create_subprocess_*``) or is
      ``*``;
    * the module under another name (``import os as o``) or handed on as a
      value (``sp = subprocess``), so calls through it cannot hide;
    * ``getattr(module, name)`` unless ``name`` is a constant that cannot
      start a program (``getattr(os, "O_NOFOLLOW", None)`` is fine);
    * ``__import__(...)`` and ``importlib.import_module(...)``;
    * any list or tuple literal whose first item is "git".
    """
    found = []
    tree = ast.parse(source)
    allowed = {
        id(node.value) for node in ast.walk(tree) if isinstance(node, ast.Attribute)
    }
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id == "getattr"
            and len(node.args) >= 2
            and isinstance(node.args[0], ast.Name)
            and isinstance(node.args[1], ast.Constant)
            and isinstance(node.args[1].value, str)
            and not _is_launch_name(node.args[0].id, node.args[1].value)
        ):
            allowed.add(id(node.args[0]))
    for node in ast.walk(tree):
        if isinstance(node, ast.Name):
            if node.id in _LAUNCH_MODULES and id(node) not in allowed:
                found.append(node.lineno)
        elif isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name):
            if _is_launch_name(node.value.id, node.attr):
                found.append(node.lineno)
        elif isinstance(node, ast.ImportFrom) and node.module in _LAUNCH_MODULES:
            if any(_is_launch_name(node.module, a.name) for a in node.names):
                found.append(node.lineno)
        elif isinstance(node, ast.Import):
            for alias in node.names:
                if alias.name in _LAUNCH_MODULES and alias.asname not in (
                    None,
                    alias.name,
                ):
                    found.append(node.lineno)
        elif isinstance(node, ast.Call) and _is_dynamic_import(node.func):
            found.append(node.lineno)
        elif isinstance(node, (ast.List, ast.Tuple)) and node.elts:
            first = node.elts[0]
            if isinstance(first, ast.Constant) and first.value == "git":
                found.append(node.lineno)
    return sorted(set(found))


def test_ratchet_detects_planted_launches():
    # Negative controls for the ratchet itself.
    planted = {
        'import subprocess\nsubprocess.run(["git", "diff"])\n': [2],
        'import subprocess\nGIT = "git"\nsubprocess.run([GIT, "diff"])\n': [3],
        'import os\nos.system("git diff")\n': [2],
        'import os\nos.execvp("git", ["git"])\n': [2],
        "from subprocess import Popen\n": [1],
        "import subprocess as sp\n": [1],
        'cmd = ("git", "diff")\n': [1],
        "import subprocess\nraise subprocess.TimeoutExpired('x', 1)\n": [],
        "import os as o\n": [1],
        "import pty as p\n": [1],
        "from os import *\n": [1],
        "import subprocess\nsp = subprocess\n": [2],
        "import subprocess\ngetattr(subprocess, 'run')\n": [2],
        "import importlib\nimportlib.import_module('subprocess')\n": [2],
        "__import__('subprocess')\n": [1],
        "import os\nos.path.join('a', 'b')\n": [],
        "import os\ngetattr(os, 'O_NOFOLLOW', None)\n": [],
        "import os\ngetattr(os, 'system')\n": [2],
        "import os\nname = 'system'\ngetattr(os, name)\n": [3],
    }
    for source, lines in planted.items():
        assert _launch_sites(source) == lines, source


def test_only_gitexec_and_executor_start_programs():
    checked = 0
    offenders = []
    for directory in (SRC, SRC.parent.parent / "tools"):
        for path in sorted(directory.rglob("*.py")):
            checked += 1
            if path.parent == SRC and path.name in _LAUNCHERS:
                continue
            for line in _launch_sites(path.read_text(encoding="utf-8")):
                offenders.append(f"{path.name}:{line}")
    assert checked > 10, f"walked only {checked} files"
    assert offenders == [], f"start git through gitexec.run_git: {offenders}"


def test_executor_starts_no_git_itself():
    # The executor may start programs, but never git by name.
    source = (SRC / "executor.py").read_text(encoding="utf-8")
    assert '"git"' not in source and "'git'" not in source


# =========================================================================
# Hostile repository fixture
# =========================================================================


class Hostile:
    """A two-commit repository plus a trap script that leaves a marker."""

    def __init__(self, root: Path):
        if sys.platform == "win32":
            skip(
                "the planted traps are POSIX shell scripts; "
                "the hardening is covered by the argument tests"
            )
        if shutil.which("git") is None:
            skip("git is not installed")
        self.root = root
        self.dir = root / "repo"
        self.marker = root / "trap-fired"
        self.trap = root / "trap.sh"
        self.env = {
            **os.environ,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
        }
        for key in (
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "ALL_PROXY",
            "all_proxy",
        ):
            self.env.pop(key, None)
        self.trap.write_text(
            f"#!/bin/sh\ntouch '{self.marker}'\ncat \"$1\" 2>/dev/null\nexit 0\n"
        )
        self.trap.chmod(0o755)
        self.dir.mkdir()
        self.git("init", "-q", "-b", "main")
        self.write("code/packages/python/demo/BUILD", "python3 -m pytest\n")
        self.write("code/packages/python/demo/ci.txt", "one\n")
        self.git("add", "-A")
        self.git("commit", "-qm", "base")
        self.git("branch", "base")
        self.write(
            "code/packages/python/demo/BUILD", "python3 -m pytest\nruff check .\n"
        )
        self.write("code/packages/python/demo/ci.txt", "two\n")
        self.git("add", "-A")
        self.git("commit", "-qm", "change")

    def git(self, *args: str, cwd: Path | None = None) -> str:
        result = subprocess.run(
            [
                "git",
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
                *args,
            ],
            cwd=cwd or self.dir,
            env=self.env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert result.returncode == 0, f"git {args}: {result.stderr}"
        return result.stdout.strip()

    def plain(self, *args: str, extra_env: dict[str, str] | None = None) -> None:
        """The negative control: an unhardened git, result ignored."""
        subprocess.run(
            ["git", *args],
            cwd=self.dir,
            env={**self.env, **(extra_env or {})},
            capture_output=True,
            check=False,
        )

    def write(self, rel: str, body: str) -> None:
        path = self.dir / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body)

    def tripped(self) -> bool:
        if self.marker.exists():
            self.marker.unlink()
            return True
        return False

    def drop_object(self, oid: str) -> None:
        (self.dir / ".git" / "objects" / oid[:2] / oid[2:]).unlink()

    def claim_partial_clone(self, url: str) -> None:
        self.git("config", "core.repositoryformatversion", "1")
        self.git("config", "extensions.partialClone", "origin")
        self.git("config", "remote.origin.promisor", "true")
        self.git("config", "remote.origin.url", url)


# =========================================================================
# 3. Planted programs
# =========================================================================


def test_patch_diff_runs_no_external_diff_or_textconv(tmp_path):
    h = Hostile(tmp_path)
    for key in ("diff.external", "diff.trap.textconv"):
        h.git("config", key, str(h.trap))
        h.write(".git/info/attributes", "* diff=trap\n")
        h.plain(
            "diff",
            "--unified=0",
            "base...HEAD",
            "--",
            "code/packages/python/demo/ci.txt",
        )
        assert h.tripped(), f"negative control: {key} did not fire"
        patch = _get_file_diff(h.dir, "base", "code/packages/python/demo/ci.txt")
        assert patch is not None and "+two" in patch
        assert not h.tripped(), f"the build tool's patch diff ran {key}"
        h.git("config", "--unset", key)


def test_commands_run_no_fsmonitor(tmp_path):
    h = Hostile(tmp_path)
    h.git("config", "core.fsmonitor", str(h.trap))
    h.plain("diff", "--name-only")
    assert h.tripped(), "negative control: core.fsmonitor did not fire"
    # run_git refuses a working-tree diff outright (see the next test), so
    # check the -c layer by itself with the same arguments and environment.
    result = subprocess.run(
        [gitexec.resolve_git(h.dir), *gitexec.git_args("diff", "--name-only")],
        cwd=h.dir,
        env=gitexec.git_env(h.dir),
        capture_output=True,
        check=False,
    )
    assert result.returncode == 0
    assert not h.tripped(), "the hardened arguments ran core.fsmonitor"
    assert get_changed_files(h.dir, "base") == [
        "code/packages/python/demo/BUILD",
        "code/packages/python/demo/ci.txt",
    ]
    assert not h.tripped()


def test_no_diff_reads_the_working_tree(tmp_path):
    # A working-tree or index diff runs filter.<driver>.clean on files whose
    # cached stat looks stale; no -c setting can blank every driver name.
    # run_git refuses every diff; diff_commits passes git two commit ids and
    # options from a fixed list, so no argument shape reaches the work tree.
    h = Hostile(tmp_path)
    h.git("commit", "--allow-empty", "-qm", "fix..thing")
    h.git("config", "filter.t.clean", str(h.trap))
    h.write(".git/info/attributes", "* filter=t\n")
    stale = h.dir / "code/packages/python/demo/ci.txt"

    def make_stale() -> None:
        os.utime(stale, (1, 1))

    make_stale()
    h.plain("diff", "--name-only")
    assert h.tripped(), "negative control: filter.t.clean did not run"
    # Shapes that once slipped past an argument-counting guard: an option's
    # value read as a revision, or one revision containing "..".
    for shape in (("-G", "x", "HEAD", "--"), (":/fix..thing", "--")):
        make_stale()
        h.plain("diff", "--name-only", *shape)
        assert h.tripped(), f"negative control: {shape} did not reach the work tree"
    for subcommand in ("status", "ls-files", "add", "checkout", "fetch"):
        raised = False
        try:
            gitexec.run_git(h.dir, subcommand)
        except ValueError:
            raised = True
        assert raised, f"run_git accepted {subcommand}"
    for args in (
        ("--name-only",),
        ("--cached", "--"),
        ("base", "HEAD", "--"),
        ("-G", "x", "HEAD", "--"),
    ):
        raised = False
        try:
            gitexec.run_git(h.dir, "diff", *args)
        except ValueError:
            raised = True
        assert raised, f"run_git accepted diff {args}"
    for option in ("-G", "-O", "-S", "-l", "--output", "--cached", "--no-index", "x"):
        raised = False
        try:
            gitexec.diff_commits(h.dir, "base", "HEAD", option)
        except ValueError:
            raised = True
        assert raised, f"diff_commits accepted option {option!r}"
    # Revisions are resolved to commit ids: odd spellings are either a
    # commit (diffed as one) or nothing (no diff at all).
    for base in (
        "base",
        ":/fix..thing",
        "HEAD^{/fix..thing}",
        "-G",
        "--cached",
        "x..y",
    ):
        for merge_base in (True, False):
            make_stale()
            gitexec.diff_commits(
                h.dir, base, "HEAD", "--name-only", merge_base=merge_base
            )
            assert not h.tripped(), f"diff_commits({base!r}) ran the clean filter"
    for option_like in ("-G", "--default=HEAD", "--all"):
        result = gitexec.diff_commits(h.dir, option_like, "HEAD", "--name-only")
        assert result.returncode != 0, f"{option_like!r} must not resolve"
    result = gitexec.diff_commits(h.dir, "base", "HEAD", "--name-only", text=True)
    assert result.returncode == 0 and "ci.txt" in result.stdout


class _RecordingPopen:
    """A stand-in for subprocess.Popen that records how it was called.

    Nothing starts: communicate() answers at once with empty output and
    exit code 0, so a test can check the arguments gitexec passes (argv,
    env, executable, stdin) without running the program it names.
    """

    def __init__(self, seen: list, argv, **kwargs):
        seen.append((argv, kwargs))
        empty = "" if kwargs.get("text") else b""
        self._output = (empty, empty)
        self.returncode = 0
        # No real pipes: _run closes these after a failed read on POSIX.
        self.stdout = None
        self.stderr = None

    def communicate(self, timeout=None):
        return self._output

    def kill(self):
        pass

    def wait(self, timeout=None):
        return self.returncode


def _record_launches(monkeypatch) -> list:
    """Replace gitexec's Popen with _RecordingPopen; return its record."""
    seen: list = []
    monkeypatch.setattr(
        gitexec.subprocess,
        "Popen",
        lambda argv, **kwargs: _RecordingPopen(seen, argv, **kwargs),
    )
    return seen


def test_run_git_closes_standard_input(monkeypatch):
    seen = _record_launches(monkeypatch)
    gitexec.run_git(Path("."), "rev-parse", "HEAD")
    assert seen and seen[0][1]["stdin"] is subprocess.DEVNULL


# A "git" that exits at once but leaves a child holding its stdout and
# stderr open. The read must end at the timeout, as TimeoutExpired, on
# every platform: never wait for the child, never return a short answer.
def test_a_pipe_held_open_after_git_exits_ends_at_the_timeout(tmp_path):
    if sys.platform == "win32":
        skip("needs /bin/sh")
    pid_file = tmp_path / "child.pid"
    script = tmp_path / "git"
    script.write_text(
        f"#!/bin/sh\n/bin/sleep 8 &\necho $! > '{pid_file}'\nprintf partial\nexit 0\n"
    )
    script.chmod(0o755)
    git = gitexec.HostGit(program=str(script), env={})
    started = time.monotonic()
    try:
        try:
            gitexec._run(git, tmp_path, "rev-parse", "HEAD", timeout=1, text=True)
        except subprocess.TimeoutExpired:
            pass
        else:
            fail("a pipe held open after git exited was read as an answer")
        assert time.monotonic() - started < 5
    finally:
        # The child only has to outlast the timeout; do not let it outlive
        # the test.
        with contextlib.suppress(OSError, ValueError):
            os.kill(int(pid_file.read_text().strip()), signal.SIGKILL)


# Control: the same shape with no child left behind is a plain answer.
def test_a_git_that_closes_its_pipes_is_read_in_full(tmp_path):
    if sys.platform == "win32":
        skip("needs /bin/sh")
    script = tmp_path / "git"
    script.write_text("#!/bin/sh\nprintf whole\nexit 3\n")
    script.chmod(0o755)
    git = gitexec.HostGit(program=str(script), env={})
    result = gitexec._run(git, tmp_path, "rev-parse", "HEAD", timeout=5, text=True)
    assert (result.returncode, result.stdout) == (3, "whole")


def test_a_timed_out_git_has_its_pipes_closed_on_posix(tmp_path, monkeypatch):
    # POSIX reads in the calling thread, so after the kill the pipes can be
    # closed at once rather than left for the garbage collector.
    if sys.platform == "win32":
        skip("needs /bin/sh; Windows leaves the pipes to its reader threads")
    script = tmp_path / "git"
    script.write_text("#!/bin/sh\nexec /bin/sleep 5\n")
    script.chmod(0o755)
    started: list = []
    real_popen = subprocess.Popen

    def spy(argv, **kwargs):
        started.append(real_popen(argv, **kwargs))
        return started[-1]

    monkeypatch.setattr(gitexec.subprocess, "Popen", spy)
    git = gitexec.HostGit(program=str(script), env={})
    try:
        gitexec._run(git, tmp_path, "rev-parse", "HEAD", timeout=0.5, text=False)
    except subprocess.TimeoutExpired:
        pass
    else:
        fail("a git that outlived the timeout was read as an answer")
    (process,) = started
    assert process.returncode is not None, "git was not reaped"
    assert process.stdout.closed and process.stderr.closed


class _InterruptedPopen(_RecordingPopen):
    """communicate() is interrupted; records whether git was killed."""

    killed = False

    def communicate(self, timeout=None):
        raise KeyboardInterrupt

    def kill(self):
        type(self).killed = True


def test_git_is_killed_when_the_read_is_interrupted(monkeypatch):
    # Not only a timeout: whatever ends the read, git must not outlive it.
    _InterruptedPopen.killed = False
    seen: list = []
    monkeypatch.setattr(
        gitexec.subprocess,
        "Popen",
        lambda argv, **kwargs: _InterruptedPopen(seen, argv, **kwargs),
    )
    try:
        gitexec.run_git(Path("."), "rev-parse", "HEAD")
    except KeyboardInterrupt:
        pass
    else:
        fail("the interrupt was swallowed")
    assert _InterruptedPopen.killed


class _UnreadPopen(_RecordingPopen):
    """git exits 0, but a reader thread failed: its output is None."""

    def communicate(self, timeout=None):
        return (None, None)


def test_output_that_was_not_read_is_a_failure(monkeypatch):
    # On Windows a failed reader thread leaves None behind even when git
    # exited 0; that must not reach callers as a success.
    seen: list = []
    monkeypatch.setattr(
        gitexec.subprocess,
        "Popen",
        lambda argv, **kwargs: _UnreadPopen(seen, argv, **kwargs),
    )
    for text in (True, False):
        result = gitexec.run_git(Path("."), "rev-parse", "HEAD", text=text)
        assert result.returncode != 0
        assert result.stdout == ("" if text else b"")


# =========================================================================
# 4. No fetch
# =========================================================================


# Git's reasons for refusing a lazy fetch: the first from GIT_NO_LAZY_FETCH
# (gits 2.44 to 2.55 print it), the second from the empty GIT_ALLOW_PROTOCOL.
# Newer gits refuse under GIT_NO_LAZY_FETCH without a word and report only
# the missing object, so a test proving *why* git failed also accepts
# stderr naming the object it dropped (_failed_on_missing).
_FETCH_REFUSED = ("lazy fetching disabled", "not allowed")


def _failed_on_missing(stderr: str, dropped: str) -> bool:
    """Whether git failed on the dropped object: a stated refusal, or its id."""
    return any(reason in stderr for reason in _FETCH_REFUSED) or dropped in stderr


def _partial_clone_with_trapped_upload_pack(tmp_path: Path) -> tuple[Hostile, str]:
    """A partial clone whose upload-pack is the trap, missing one tree.

    Returns the repository and the dropped tree's id.
    """
    h = Hostile(tmp_path)
    tree = h.git("rev-parse", "HEAD:code/packages/python/demo")
    h.claim_partial_clone(str(h.dir))
    h.git("config", "remote.origin.uploadpack", str(h.trap))
    h.git("config", "protocol.file.allow", "always")
    h.drop_object(tree)
    h.plain("diff", "--name-only", "base...HEAD", "--")
    assert h.tripped(), "negative control: a plain diff did not lazy-fetch"
    return h, tree


def test_no_lazy_fetch_runs_upload_pack(tmp_path):
    h, tree = _partial_clone_with_trapped_upload_pack(tmp_path)
    # The diff cannot complete without the tree, so there is no change list
    # (the caller then uses the hash cache); nothing was fetched.
    assert get_changed_files(h.dir, "base") is None
    assert not h.tripped(), "the build tool's git lazy-fetched, running upload-pack"
    assert _get_file_diff(h.dir, "base", "code/packages/python/demo/ci.txt") is None
    assert not h.tripped()
    # And it failed because the fetch was refused, not for another reason.
    result = gitexec.diff_commits(h.dir, "base", "HEAD", "--name-only", text=True)
    assert result.returncode != 0
    assert _failed_on_missing(result.stderr, tree), result.stderr
    assert not h.tripped()


def test_each_fetch_layer_holds_on_its_own(tmp_path):
    # GIT_NO_LAZY_FETCH needs git 2.44 (or a backport); an empty
    # GIT_ALLOW_PROTOCOL works on every git. Each must refuse alone.
    h, tree = _partial_clone_with_trapped_upload_pack(tmp_path)
    layers = {
        "GIT_NO_LAZY_FETCH": "lazy fetching disabled",
        "GIT_ALLOW_PROTOCOL": "not allowed",
    }
    # Each layer is switched off by the value that disables it, not by
    # deleting it, so an inherited variable cannot stand in for it.
    disabled = {"GIT_NO_LAZY_FETCH": "0", "GIT_ALLOW_PROTOCOL": "file"}
    saved = dict(gitexec.HARDENED_ENV)

    def diff_with(**overrides: str) -> tuple[subprocess.CompletedProcess, bool]:
        gitexec.HARDENED_ENV.clear()
        gitexec.HARDENED_ENV.update(saved)
        gitexec.HARDENED_ENV.update(overrides)
        result = gitexec.diff_commits(h.dir, "base", "HEAD", "--name-only", text=True)
        return result, h.tripped()

    try:
        # Control: with both layers off, the rest of the hardening does not
        # stop the fetch. So a refusal below is that one layer's own.
        _, tripped = diff_with(**disabled)
        assert tripped, "control: the hardened git with both layers off did not fetch"
        for kept, reason in layers.items():
            other = next(name for name in layers if name != kept)
            result, tripped = diff_with(**{other: disabled[other]})
            if kept == "GIT_NO_LAZY_FETCH" and tripped and reason not in result.stderr:
                # A git without GIT_NO_LAZY_FETCH (before 2.44, unless
                # backported) fetched: only the protocol layer protects it,
                # which the next pass checks. Say so rather than pass quietly.
                warnings.warn("this git ignores GIT_NO_LAZY_FETCH", stacklevel=1)
                continue
            assert result.returncode != 0, f"{kept} alone: git succeeded"
            assert not tripped, f"{kept} alone did not stop upload-pack"
            # Gits from 2.56 refuse under GIT_NO_LAZY_FETCH without a word
            # and name only the missing object.
            assert reason in result.stderr or (
                kept == "GIT_NO_LAZY_FETCH" and tree in result.stderr
            ), f"{kept} alone failed for another reason: {result.stderr}"
    finally:
        gitexec.HARDENED_ENV.clear()
        gitexec.HARDENED_ENV.update(saved)


def test_no_https_request(tmp_path):
    h = Hostile(tmp_path)
    listener = socket.socket()
    listener.bind(("127.0.0.1", 0))
    listener.listen()
    listener.settimeout(0.2)
    connections = []
    stop = threading.Event()

    def accept() -> None:
        while not stop.is_set():
            try:
                conn, _ = listener.accept()
            except (TimeoutError, OSError):
                continue
            connections.append(1)
            conn.close()

    thread = threading.Thread(target=accept, daemon=True)
    thread.start()
    try:
        victim = tmp_path / "victim"
        victim.write_text("victim-original")
        blob = h.git("rev-parse", "base:code/packages/python/demo/ci.txt")
        host, port = listener.getsockname()
        h.claim_partial_clone(f"https://{host}:{port}/repo")
        h.git("config", "http.cookieFile", str(victim))
        h.git("config", "http.saveCookies", "true")
        h.git("config", "http.sslVerify", "false")
        h.drop_object(blob)
        h.plain(
            "diff",
            "--unified=0",
            "base...HEAD",
            "--",
            "code/packages/python/demo/ci.txt",
            extra_env={"GIT_ALLOW_PROTOCOL": "https", "GIT_TERMINAL_PROMPT": "0"},
        )
        stop.wait(0.3)
        assert connections, (
            "negative control: a plain diff did not try to fetch over https"
        )
        connections.clear()
        # The build tool's git runs with the test's environment, so clear
        # any proxy for it too: a refused request must be ours, not a proxy's.
        saved = {
            k: os.environ.pop(k)
            for k in list(os.environ)
            if k.lower() in ("https_proxy", "http_proxy", "all_proxy")
        }
        try:
            assert (
                _get_file_diff(h.dir, "base", "code/packages/python/demo/ci.txt")
                is None
            )
            result = gitexec.diff_commits(
                h.dir,
                "base",
                "HEAD",
                "--unified=0",
                paths=("code/packages/python/demo/ci.txt",),
                text=True,
            )
            assert _failed_on_missing(result.stderr, blob), result.stderr
        finally:
            os.environ.update(saved)
        stop.wait(0.3)
        assert connections == [], "the build tool's git made an https connection"
        assert victim.read_text() == "victim-original"
    finally:
        stop.set()
        thread.join()
        listener.close()


# =========================================================================
# 5. Submodules
# =========================================================================


def test_submodule_diff_starts_no_unhardened_child(tmp_path):
    h = Hostile(tmp_path)
    sub = tmp_path / "sub"
    sub.mkdir()
    h.git("init", "-q", "-b", "main", cwd=sub)
    (sub / "f.txt").write_text("a\n")
    h.git("add", "-A", cwd=sub)
    h.git("commit", "-qm", "a", cwd=sub)
    h.git(
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        str(sub),
        "vendored",
    )
    h.git("commit", "-qm", "add submodule")
    h.git("branch", "-f", "base")
    (h.dir / "vendored" / "f.txt").write_text("b\n")
    h.git("commit", "-qam", "change inside", cwd=h.dir / "vendored")
    h.git("commit", "-qam", "bump submodule")
    h.git("config", "diff.submodule", "diff")
    h.git("config", "diff.external", str(h.trap), cwd=h.dir / "vendored")
    h.plain("diff", "--no-ext-diff", "base...HEAD", "--", "vendored")
    assert h.tripped(), (
        "negative control: the submodule child diff did not run diff.external"
    )
    patch = _get_file_diff(h.dir, "base", "vendored")
    assert patch is not None
    assert not h.tripped(), (
        "the build tool's diff started an unhardened submodule child diff"
    )


# =========================================================================
# 6. Fail closed
# =========================================================================


def test_unreadable_ci_workflow_patch_selects_every_toolchain(tmp_path):
    not_a_repo = tmp_path / "plain-directory"
    not_a_repo.mkdir()
    assert _get_file_diff(not_a_repo, "base", CI_WORKFLOW_PATH) is None
    change = analyze_ci_workflow_changes(not_a_repo, "base")
    assert change.requires_full_rebuild
    assert change.toolchains == frozenset(_TOOLCHAIN_MARKERS)


def _hostile_ci_edit(tmp_path: Path) -> Hostile:
    """A repository whose last commit makes a shared (non-toolchain) ci.yml edit."""
    h = Hostile(tmp_path)
    h.write(CI_WORKFLOW_PATH, "jobs:\n  build:\n    runs-on: ubuntu-latest\n")
    h.git("add", "-A")
    h.git("commit", "-qm", "ci")
    h.git("branch", "-f", "base")
    h.write(CI_WORKFLOW_PATH, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n")
    h.git("add", "-A")
    h.git("commit", "-qm", "ci change")
    clean = analyze_ci_workflow_changes(h.dir, "base")
    assert clean.requires_full_rebuild, "a runs-on edit must force a full rebuild"
    return h


def _plain_output(h: Hostile, *args: str) -> str:
    """The negative control's output: an unhardened git."""
    return subprocess.run(
        ["git", *args],
        cwd=h.dir,
        env=h.env,
        capture_output=True,
        text=True,
        check=False,
    ).stdout


def _assert_read_ci_edit(h: Hostile, label: str) -> None:
    """The hardened git really read the shared edit's hunk.

    The fail-closed fallback also answers "full rebuild", so a test that
    checks only that answer cannot tell a read patch from an unreadable one.
    """
    patch = _get_file_diff(h.dir, "base", CI_WORKFLOW_PATH)
    assert patch is not None, f"{label}: the patch was unreadable"
    assert "+    runs-on: ubuntu-24.04\n" in patch, label
    assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild, label


def test_inter_hunk_context_cannot_fuse_ci_workflow_hunks(tmp_path):
    # diff.interHunkContext fuses nearby hunks even under --unified=0, and
    # the unchanged lines between them become context. A setup-python bump
    # and a shared "run:" edit two lines below then read as one python-only
    # hunk, and ci.yml no longer forces a full rebuild.
    h = _hostile_ci_edit(tmp_path)
    steps = (
        "jobs:\n  a:\n    steps:\n"
        "      - uses: actions/setup-python@{}\n"
        "        name: x\n"
        "        run: {}\n"
    )
    h.write(CI_WORKFLOW_PATH, steps.format("v5", "echo hi"))
    h.git("commit", "-qam", "ci base")
    h.git("branch", "-f", "base")
    h.write(CI_WORKFLOW_PATH, steps.format("v6", "./evil.sh"))
    h.git("commit", "-qam", "ci edit")
    assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild
    h.git("config", "diff.interHunkContext", "5")
    fused = _plain_output(
        h, "diff", "--unified=0", "base...HEAD", "--", CI_WORKFLOW_PATH
    )
    assert fused.count("\n@@ ") == 1, f"negative control: no fusion\n{fused}"
    assert not analyze_ci_workflow_patch(fused).requires_full_rebuild, (
        "negative control"
    )
    patch = _get_file_diff(h.dir, "base", CI_WORKFLOW_PATH)
    assert patch is not None and patch.count("\n@@ ") == 2, patch
    assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild


def test_grafts_cannot_hide_committed_changes(tmp_path):
    # .git/info/grafts rewrites a commit's parents for rev-parse, merge-base
    # and diff alike. Giving the base the branch's first commit X as a parent
    # moves the merge base forward to X, and the three-dot diff drops X's
    # changes (ci.yml included) while exiting 0.
    #
    #   honest:  P <- base <- X <- HEAD        grafted:  P <- X <- base
    #                                                         ^-- HEAD
    #
    # X also gets base's old parent P, or base and X would be each other's
    # ancestors. Git walks such a cycle by commit date, so the control would
    # pass or fail with the second the commits happened to land in (#21853).
    h = _hostile_ci_edit(tmp_path)
    h.write("code/packages/python/other/x.txt", "x\n")
    h.git("add", "-A")
    h.git("commit", "-qm", "second package")
    base, x, p = (h.git("rev-parse", rev) for rev in ("base", "HEAD~1", "base~1"))
    h.write(".git/info/grafts", f"{base} {x}\n{x} {p}\n")
    plain = _plain_output(h, "diff", "--name-only", "base...HEAD", "--")
    assert plain == "code/packages/python/other/x.txt\n", f"negative control: {plain!r}"
    assert get_changed_files(h.dir, "base") == [
        CI_WORKFLOW_PATH,
        "code/packages/python/other/x.txt",
    ]
    assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild


def _forge_commit_graph_tree(h: Hostile, old_tree: str, new_tree: str) -> None:
    """Record ``new_tree`` as the root tree of the commit whose tree is ``old_tree``.

    Git takes a commit's tree from ``.git/objects/info/commit-graph`` instead
    of reading the commit object, and does not check the file's trailing
    checksum when it loads it, so swapping the 20 bytes is enough.
    """
    graph = h.dir / ".git" / "objects" / "info" / "commit-graph"
    data = graph.read_bytes()
    old, new = bytes.fromhex(old_tree), bytes.fromhex(new_tree)
    assert len(old) == len(new) == 20, "SHA-1 tree ids"
    assert data.count(old) == 1, "the tree is recorded exactly once"
    # Git writes the file read-only. Root writes over that anyway; a CI
    # runner's user cannot, so make it writable first.
    graph.chmod(0o600)
    graph.write_bytes(data.replace(old, new))


def _layer_output(
    h: Hostile, args: list[str], extra_env: dict[str, str] | None = None
) -> str:
    """Run one hardening layer by itself: hardened env plus ``extra_env``."""
    result = subprocess.run(
        ["git", *args],
        cwd=h.dir,
        env={**gitexec.git_env(h.dir), **(extra_env or {})},
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    return result.stdout


def test_commit_graph_cannot_swap_a_commits_tree(tmp_path, monkeypatch):
    # A planted commit-graph that records the base's tree for HEAD makes the
    # diff between the two commit ids (the only diff shape diff_commits
    # runs) list nothing, while git exits 0.
    h = _hostile_ci_edit(tmp_path)
    base_id, head_id = h.git("rev-parse", "base"), h.git("rev-parse", "HEAD")
    head_tree, base_tree = (
        h.git("rev-parse", "HEAD^{tree}"),
        h.git("rev-parse", "base^{tree}"),
    )
    h.git("commit-graph", "write", "--reachable")
    _forge_commit_graph_tree(h, head_tree, base_tree)
    plain = _plain_output(h, "diff", "--name-only", base_id, head_id, "--")
    assert plain == "", f"negative control: {plain!r}"
    assert get_changed_files(h.dir, "base") == [CI_WORKFLOW_PATH]
    _assert_read_ci_edit(h, "forged commit-graph")
    # Each layer is needed. Without the -c setting the graph is on by
    # default; an inherited GIT_TEST_COMMIT_GRAPH=1 that won over the
    # environment override would make git ignore core.commitGraph=false.
    full = gitexec.git_args("diff", "--name-only", base_id, head_id, "--")
    at = full.index("core.commitGraph=false")
    without_config = full[: at - 1] + full[at + 1 :]
    assert _layer_output(h, without_config) == "", "without core.commitGraph=false"
    assert _layer_output(h, full, {"GIT_TEST_COMMIT_GRAPH": "1"}) == "", (
        "GIT_TEST_COMMIT_GRAPH=1"
    )
    assert _layer_output(h, full) == f"{CI_WORKFLOW_PATH}\n"
    # The build tool's own override wins over an inherited value.
    monkeypatch.setenv("GIT_TEST_COMMIT_GRAPH", "1")
    assert get_changed_files(h.dir, "base") == [CI_WORKFLOW_PATH]


def test_color_config_cannot_hide_ci_workflow_lines(tmp_path):
    h = _hostile_ci_edit(tmp_path)
    for key in ("color.diff", "color.ui"):
        h.git("config", key, "always")
        plain = subprocess.run(
            ["git", "diff", "--unified=0", "base...HEAD", "--", CI_WORKFLOW_PATH],
            cwd=h.dir,
            env=h.env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert "\x1b[" in plain.stdout, f"negative control: {key} did not color"
        _assert_read_ci_edit(h, key)
        h.git("config", "--unset", key)


def test_binary_attribute_cannot_hide_ci_workflow_lines(tmp_path):
    h = _hostile_ci_edit(tmp_path)
    for attributes, config in (
        (f"{CI_WORKFLOW_PATH} -diff\n", ()),
        (f"{CI_WORKFLOW_PATH} diff=bin\n", ("diff.bin.binary", "true")),
    ):
        h.write(".git/info/attributes", attributes)
        if config:
            h.git("config", *config)
        plain = subprocess.run(
            ["git", "diff", "--unified=0", "base...HEAD", "--", CI_WORKFLOW_PATH],
            cwd=h.dir,
            env=h.env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert "Binary files" in plain.stdout, f"negative control: {attributes!r}"
        _assert_read_ci_edit(h, attributes)


def test_patch_without_hunks_reads_as_unreadable():
    from build_tool.ci_workflow import _is_readable_patch

    assert _is_readable_patch("")
    assert _is_readable_patch(
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"
    )
    assert not _is_readable_patch(
        "diff --git a/x b/x\nBinary files a/x and b/x differ\n"
    )
    assert not _is_readable_patch(
        "diff --git a/x b/x\nold mode 100644\nnew mode 100755\n"
    )


def test_blocking_config_include_times_out_to_every_toolchain(tmp_path, monkeypatch):
    import build_tool.ci_workflow as ci_workflow

    h = _hostile_ci_edit(tmp_path)
    fifo = tmp_path / "include.fifo"
    os.mkfifo(fifo)
    h.git("config", "include.path", str(fifo))
    monkeypatch.setattr(ci_workflow, "_DIFF_TIMEOUT_SECONDS", 1)
    change = analyze_ci_workflow_changes(h.dir, "base")
    assert change.requires_full_rebuild
    assert change.toolchains == frozenset(_TOOLCHAIN_MARKERS)


def test_mode_only_ci_workflow_change_selects_every_toolchain(tmp_path):
    # A header with no hunk: there are no lines to classify, and the edit is
    # real, so it must not read as "no toolchain changed".
    h = _hostile_ci_edit(tmp_path)
    h.git("branch", "-f", "base")
    (h.dir / CI_WORKFLOW_PATH).chmod(0o755)
    h.git("add", "-A")
    h.git("commit", "-qm", "mode only")
    assert _get_file_diff(h.dir, "base", CI_WORKFLOW_PATH) is None
    change = analyze_ci_workflow_changes(h.dir, "base")
    assert change.requires_full_rebuild
    assert change.toolchains == frozenset(_TOOLCHAIN_MARKERS)


def test_relocated_work_tree_cannot_empty_answers(tmp_path):
    # core.worktree aimed at the checkout's parent makes git treat the
    # checkout as a subdirectory; diff.relative then cuts every diff down to
    # that prefix. Exit 0 with nothing would read as "nothing changed".
    h = _hostile_ci_edit(tmp_path)
    h.git("config", "core.worktree", str(h.dir.parent))
    h.git("config", "diff.relative", "true")
    plain = subprocess.run(
        ["git", "diff", "--name-only", "base...HEAD", "--"],
        cwd=h.dir,
        env=h.env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert plain.returncode == 0 and plain.stdout == "", "negative control"
    assert get_changed_files(h.dir, "base") == [CI_WORKFLOW_PATH]
    _assert_read_ci_edit(h, "relocated work tree")
    # Each of the two layers keeps the answer whole by itself.
    for dropped in ("--work-tree=.", "--no-relative"):
        args = [
            a
            for a in gitexec.git_args("diff", "--name-only", "base", "HEAD", "--")
            if a != dropped
        ]
        layer = subprocess.run(
            ["git", *args],
            cwd=h.dir,
            env=gitexec.git_env(h.dir),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            check=False,
        )
        assert layer.returncode == 0, f"without {dropped}"
        assert layer.stdout == f"{CI_WORKFLOW_PATH}\n", f"without {dropped}"


def test_missing_ci_workflow_blob_forces_a_full_rebuild(tmp_path):
    # The change list needs only trees, so ci.yml is listed; its patch needs
    # the blob, which the hardened git never fetches. The shared edit it
    # hides must still force a full rebuild.
    h = _hostile_ci_edit(tmp_path)
    blob = h.git("rev-parse", f"HEAD:{CI_WORKFLOW_PATH}")
    h.claim_partial_clone(str(h.dir))
    h.drop_object(blob)
    assert CI_WORKFLOW_PATH in get_changed_files(h.dir, "base")
    change = analyze_ci_workflow_changes(h.dir, "base")
    assert change.requires_full_rebuild
    assert change.toolchains == frozenset(_TOOLCHAIN_MARKERS)


def test_empty_patch_for_a_listed_ci_workflow_forces_a_full_rebuild(monkeypatch):
    import build_tool.ci_workflow as ci_workflow

    monkeypatch.setattr(ci_workflow, "_get_file_diff", lambda *_: "")
    change = analyze_ci_workflow_changes(Path("."), "base")
    assert change.requires_full_rebuild


def test_shared_ci_workflow_edit_alone_plans_every_package(tmp_path):
    # ci.yml asking for a full rebuild must survive to the plan: before, the
    # remaining (no) files were mapped to packages and the plan said
    # "nothing to build".
    import json

    from build_tool.cli import main

    h = _hostile_ci_edit(tmp_path)
    plan = tmp_path / "plan.json"
    assert (
        main(["--root", str(h.dir), "--diff-base", "base", "--emit-plan", str(plan)])
        == 0
    )
    assert json.loads(plan.read_text())["affected_packages"] is None


# =========================================================================
# 7. Which git, and with what environment (issue #22382)
# =========================================================================


def _fake_git(directory: Path) -> Path:
    """An executable named like git (the content never runs)."""
    directory.mkdir(parents=True, exist_ok=True)
    name = "git.exe" if sys.platform == "win32" else "git"
    program = directory / name
    program.write_text("#!/bin/sh\nexit 0\n")
    program.chmod(0o755)
    return program


def _layout(tmp_path: Path) -> tuple[Path, Path]:
    """A repository root and a directory outside it."""
    repo = tmp_path / "work" / "repo"
    repo.mkdir(parents=True)
    outside = tmp_path / "opt" / "bin"
    outside.mkdir(parents=True)
    return repo, outside


def test_resolve_git_finds_a_git_outside_the_repository(tmp_path):
    repo, outside = _layout(tmp_path)
    program = _fake_git(outside)
    assert gitexec.resolve_git(repo, str(outside)) == os.path.realpath(program)


def test_resolve_git_refuses_a_git_inside_the_repository(tmp_path):
    repo, outside = _layout(tmp_path)
    _fake_git(repo / "tools")
    _fake_git(outside)
    # Found first on PATH, inside the repository: refused, not skipped.
    path = os.pathsep.join([str(repo / "tools"), str(outside)])
    assert gitexec.resolve_git(repo, path) is None
    # The root itself counts as inside.
    _fake_git(repo)
    assert gitexec.resolve_git(repo, str(repo)) is None


def test_resolve_git_compares_whole_components(tmp_path):
    repo, _ = _layout(tmp_path)
    sibling = repo.parent / (repo.name + "2")
    program = _fake_git(sibling)
    assert gitexec.resolve_git(repo, str(sibling)) == os.path.realpath(program)


def test_resolve_git_skips_relative_path_entries(tmp_path, monkeypatch):
    repo, outside = _layout(tmp_path)
    _fake_git(repo)
    program = _fake_git(outside)
    monkeypatch.chdir(repo)
    # "", "." and a relative directory would all find the repository's git.
    path = os.pathsep.join(["", ".", "tools", str(outside)])
    assert gitexec.resolve_git(repo, path) == os.path.realpath(program)
    assert gitexec.resolve_git(repo, os.pathsep.join(["", "."])) is None


def test_resolve_git_refuses_a_git_elsewhere_in_the_outer_checkout(tmp_path):
    # A submodule: the root has a ".git" file, the checkout around it a
    # ".git" directory. The outer checkout's git is as planted as its own.
    repo, outside = _layout(tmp_path)
    outer = repo.parent
    (outer / ".git").mkdir()
    (repo / ".git").write_text("gitdir: ../.git/modules/repo\n")
    _fake_git(outer / "tools")
    program = _fake_git(outside)
    assert gitexec.resolve_git(repo, str(outer / "tools")) is None
    assert gitexec.resolve_git(repo, str(outside)) == os.path.realpath(program)


def test_resolve_git_refuses_for_a_subdirectory_root(tmp_path):
    # --root names a directory with no ".git" of its own.
    repo, outside = _layout(tmp_path)
    (repo / ".git").mkdir()
    root = repo / "code"
    root.mkdir()
    _fake_git(repo / "tools")
    program = _fake_git(outside)
    assert gitexec.resolve_git(root, str(repo / "tools")) is None
    assert gitexec.resolve_git(root, str(outside)) == os.path.realpath(program)


def test_resolve_git_refuses_the_checkout_around_the_root_as_given(tmp_path):
    # The root is a symlink inside another checkout: a git in that checkout
    # is refused although the resolved root is elsewhere.
    repo, outside = _layout(tmp_path)
    holder = tmp_path / "holder"
    (holder / ".git").mkdir(parents=True)
    _symlink_or_skip(holder / "link", repo)
    _fake_git(holder / "tools")
    program = _fake_git(outside)
    assert gitexec.resolve_git(holder / "link", str(holder / "tools")) is None
    assert gitexec.resolve_git(holder / "link", str(outside)) == os.path.realpath(
        program
    )


def test_repositories_above(tmp_path):
    base = Path(os.path.realpath(tmp_path))
    inner = base / "outer" / "inner"
    inner.mkdir(parents=True)
    assert gitexec._repositories_above(str(inner)) == [str(inner)]
    (base / "outer" / ".git").mkdir()
    assert gitexec._repositories_above(str(inner)) == [str(base / "outer")]
    (inner / ".git").write_text("gitdir: elsewhere\n")
    assert gitexec._repositories_above(str(inner)) == [
        str(inner),
        str(base / "outer"),
    ]


def test_resolve_git_refuses_when_nothing_resolves(tmp_path):
    repo, outside = _layout(tmp_path)
    assert gitexec.resolve_git(repo, str(outside)) is None  # no git at all
    _fake_git(outside)
    assert gitexec.resolve_git(tmp_path / "missing", str(outside)) is None


def _symlink_or_skip(link: Path, target: Path) -> None:
    try:
        link.symlink_to(target, target_is_directory=target.is_dir())
    except (OSError, NotImplementedError):
        skip("symlinks are not available here")


def test_resolve_git_refuses_a_symlink_into_the_repository(tmp_path):
    repo, outside = _layout(tmp_path)
    planted = _fake_git(repo / "tools")
    name = planted.name
    _symlink_or_skip(outside / name, planted)
    # The spelling is outside; the file it reaches is inside.
    assert gitexec.resolve_git(repo, str(outside)) is None


def test_resolve_git_refuses_through_a_symlinked_root(tmp_path):
    repo, outside = _layout(tmp_path)
    alias = tmp_path / "alias"
    _symlink_or_skip(alias, repo)
    _fake_git(repo / "tools")
    # The root as given (alias) and the git as found (repo/tools) differ by
    # spelling; the resolved root catches it.
    assert gitexec.resolve_git(alias, str(repo / "tools")) is None


def test_resolve_git_sees_an_outside_alias_into_the_repository(tmp_path, monkeypatch):
    # /x/link -> repo, PATH /x/link/bin, and repo/bin/git a symlink to a
    # program outside: neither the found spelling nor the resolved file is
    # inside, but the found file's directory is.
    repo, outside = _layout(tmp_path)
    real = _fake_git(outside)
    (repo / "bin").mkdir()
    _symlink_or_skip(repo / "bin" / real.name, real)
    _symlink_or_skip(tmp_path / "link", repo)
    entry = str(tmp_path / "link" / "bin")
    assert gitexec.resolve_git(repo, entry) is None
    # Each layer refuses on its own.
    inside = gitexec._inside
    monkeypatch.setattr(gitexec, "_inside", lambda path, directory: False)
    assert gitexec.resolve_git(repo, entry) is None
    monkeypatch.setattr(gitexec, "_inside", inside)
    monkeypatch.setattr(gitexec, "_shares_dir_with", lambda program, root: False)
    assert gitexec.resolve_git(repo, entry) is None
    # Control: the outside git on its own is accepted.
    assert gitexec.resolve_git(repo, str(outside)) == os.path.realpath(real)


def test_resolve_git_relative_root_sees_a_planted_symlink_out(tmp_path, monkeypatch):
    repo, outside = _layout(tmp_path)
    real = _fake_git(outside)
    (repo / "bin").mkdir()
    _symlink_or_skip(repo / "bin" / real.name, real)
    monkeypatch.chdir(repo)
    path = os.pathsep.join([str(repo / "bin"), str(outside)])
    assert gitexec.resolve_git(".", path) is None
    assert gitexec.resolve_git(".", str(outside)) == os.path.realpath(real)


def test_resolve_git_refuses_a_symlinked_directory_under_an_alias(tmp_path):
    # /x/link -> repo, PATH /x/link/out, repo/out -> an outside directory
    # holding git: the name "out" is read from the repository.
    repo, outside = _layout(tmp_path)
    real = _fake_git(outside)
    _symlink_or_skip(repo / "out", outside)
    _symlink_or_skip(tmp_path / "link", repo)
    _symlink_or_skip(tmp_path / "link2", tmp_path / "link")
    assert gitexec.resolve_git(repo, str(tmp_path / "link" / "out")) is None
    assert gitexec.resolve_git(repo, str(tmp_path / "link2" / "out")) is None
    assert gitexec.resolve_git(repo, str(outside)) == os.path.realpath(real)


def test_resolve_git_refuses_a_chain_through_the_repository(tmp_path):
    # /opt/bin/git -> repo/tools/git -> an outside program: the middle hop
    # is the repository's.
    repo, outside = _layout(tmp_path)
    real = _fake_git(tmp_path / "elsewhere")
    (repo / "tools").mkdir()
    _symlink_or_skip(repo / "tools" / real.name, real)
    _symlink_or_skip(outside / real.name, repo / "tools" / real.name)
    assert gitexec.resolve_git(repo, str(outside)) is None


def test_walks_outside(tmp_path):
    repo = tmp_path / "repo"
    (repo / "sub").mkdir(parents=True)
    real = _fake_git(tmp_path / "opt")

    def inside(directory):
        return gitexec._inside(directory, str(repo))

    assert gitexec._walks_outside(str(real), inside)
    # ".." after a hop climbs from the link's target: /tmp/up -> repo/sub.
    _symlink_or_skip(tmp_path / "up", repo / "sub")
    climbed = os.path.join(str(tmp_path / "up"), "..", "..", "opt", real.name)
    assert not gitexec._walks_outside(climbed, inside)
    # A loop is refused at the hop limit.
    _symlink_or_skip(tmp_path / "a", tmp_path / "b")
    _symlink_or_skip(tmp_path / "b", tmp_path / "a")
    assert not gitexec._walks_outside(str(tmp_path / "a" / "git"), inside)
    # A missing name raises, and the caller refuses.
    try:
        gitexec._walks_outside(str(tmp_path / "missing" / "git"), inside)
    except OSError:
        pass
    else:
        raise AssertionError("a missing path did not raise")
    # On POSIX a backslash is part of a name, not a separator; on Cygwin
    # and MSYS such a name refuses.
    with_backslash = os.path.join(str(tmp_path), "x\\y")
    if sys.platform in ("cygwin", "msys"):
        assert not gitexec._walks_outside(with_backslash, inside)

    if os.sep == "/" and sys.platform not in ("cygwin", "msys"):
        odd = tmp_path / "a\\b"
        program = _fake_git(odd)
        assert gitexec._walks_outside(str(program), inside)


def test_plain_target_drops_the_verbatim_prefix():
    # Windows readlink spells an absolute target \\?\C:\...; the walk
    # compares spellings with C:\..., so the prefix must go (#22382).
    plain = gitexec._plain_target
    assert plain("\\\\?\\C:\\work\\repo", windows=True) == "C:\\work\\repo"
    assert plain("\\??\\C:\\work\\repo", windows=True) == "C:\\work\\repo"
    assert plain("\\\\?\\UNC\\srv\\share\\x", windows=True) == "\\\\srv\\share\\x"
    assert plain("\\\\?\\unc\\srv\\share", windows=True) == "\\\\srv\\share"
    assert plain("\\\\?\\C:\\", windows=True) == "C:\\"
    assert plain("\\\\?\\UNC\\my.server.example\\share\\git.exe", windows=True) == (
        "\\\\my.server.example\\share\\git.exe"
    )
    assert plain("\\\\?\\C:\\d\\console.txt", windows=True) == "C:\\d\\console.txt"
    assert plain("C:\\work\\repo", windows=True) == "C:\\work\\repo"
    assert plain("..\\sub", windows=True) == "..\\sub"
    # A form with no plain spelling, or a component Win32 would rewrite,
    # refuses (None): the kernel and the walk would read different files.
    for refused in (
        "\\\\?\\Volume{0b1c2d3e-0000-0000-0000-000000000000}\\x",
        "\\\\?\\GLOBALROOT\\Device\\HarddiskVolume2\\x",
        "\\\\?\\UNC",
        "\\\\?\\UNC\\srv",
        "\\\\.\\C:\\x",
        "\\\\?\\C:\\a\\..\\b",
        "\\\\?\\C:\\a\\.\\b",
        "\\\\?\\C:\\x.\\git.exe",
        "\\\\?\\C:\\x \\git.exe",
        "\\\\?\\C:\\a\\\\b",
        "\\\\?\\C:\\a/b\\git.exe",
        "\\\\?\\C:\\d\\NUL\\git.exe",
        "\\\\?\\C:\\d\\com1.txt",
        "\\\\?\\UNC\\srv\\share\\..\\x",
        # The UNC server and share are components too.
        "\\\\?\\UNC\\.\\C:\\x",
        "\\\\?\\UNC\\?\\C:\\x",
        "\\\\?\\UNC\\..\\share\\x",
        "\\\\?\\UNC\\srv/x\\share\\y",
        "\\\\?\\UNC\\srv\\NUL\\x",
        "\\\\?\\UNC\\srv.\\share\\x",
        # Device spellings Win32 still reads as devices, and streams.
        "\\\\?\\C:\\d\\NUL:",
        "\\\\?\\C:\\d\\nul .txt",
        "\\\\?\\C:\\d\\COM\u00b9",
        "\\\\?\\C:\\d\\lpt\u00b3.log",
        "\\\\?\\C:\\d\\git.exe::$DATA",
        "\\\\?\\C:\\d\\g*t.exe",
    ):
        assert plain(refused, windows=True) is None, refused
    # Elsewhere a backslash is part of a name.
    assert plain("\\\\?\\C:\\x", windows=False) == "\\\\?\\C:\\x"


def test_walk_refuses_a_target_with_no_plain_spelling(tmp_path, monkeypatch):
    # The walk refuses when _plain_target does: \\?\GLOBALROOT is not a path
    # the spelling and identity checks can follow.
    real = _fake_git(tmp_path / "opt")
    _symlink_or_skip(tmp_path / "link", real)
    monkeypatch.setattr(gitexec, "_plain_target", lambda target: None)
    assert not gitexec._walks_outside(str(tmp_path / "link"), lambda d: False)
    monkeypatch.setattr(gitexec, "_plain_target", lambda target: target)
    assert gitexec._walks_outside(str(tmp_path / "link"), lambda d: False)


def test_walk_sees_the_root_through_a_verbatim_target(tmp_path, monkeypatch):
    # The walk must read the prefixed target as the plain path: with the
    # prefix kept, a spelling-only check would miss the repository.
    if os.sep != "\\":
        return  # the verbatim form exists only on Windows
    repo = tmp_path / "repo"
    (repo / "sub").mkdir(parents=True)
    real = _fake_git(tmp_path / "opt")
    _symlink_or_skip(tmp_path / "up", repo / "sub")
    real_readlink = os.readlink

    def verbatim(path):
        target = real_readlink(path)
        return target if target.startswith("\\\\?\\") else "\\\\?\\" + target

    monkeypatch.setattr(gitexec.os, "readlink", verbatim)
    climbed = os.path.join(str(tmp_path / "up"), "..", "..", "opt", real.name)
    assert not gitexec._walks_outside(climbed, lambda d: gitexec._inside(d, str(repo)))


def test_resolve_git_runs_the_resolved_file(tmp_path):
    repo, outside = _layout(tmp_path)
    real = _fake_git(tmp_path / "real" / "bin")
    _symlink_or_skip(outside / real.name, real)
    assert gitexec.resolve_git(repo, str(outside)) == os.path.realpath(real)


def test_identity_layer_refuses_on_its_own(tmp_path, monkeypatch):
    # With the spelling layer switched off, the stat comparison alone still
    # sees the git is inside the root. Negative control: it is what refuses.
    repo, outside = _layout(tmp_path)
    _fake_git(repo / "tools")
    monkeypatch.setattr(gitexec, "_inside", lambda path, directory: False)
    assert gitexec.resolve_git(repo, str(repo / "tools")) is None
    monkeypatch.setattr(gitexec, "_shares_dir_with", lambda program, root: False)
    assert gitexec.resolve_git(repo, str(repo / "tools")) is not None


def test_identity_check_on_each_path_refuses_on_its_own(tmp_path, monkeypatch):
    # The walk asks the identity question again at the file it reaches, so
    # with the walk in place no real layout shows whether the check on the
    # program still runs. Switch the walk off and answer "inside" for one
    # path at a time.
    repo, outside = _layout(tmp_path)
    program = os.path.realpath(_fake_git(outside))
    home = os.path.dirname(program)
    monkeypatch.setattr(gitexec, "_walks_outside", lambda path, inside: True)
    for only in (program, home):
        monkeypatch.setattr(
            gitexec, "_shares_dir_with", lambda path, root, only=only: path == only
        )
        assert gitexec.resolve_git(repo, str(outside)) is None, only
    monkeypatch.setattr(gitexec, "_shares_dir_with", lambda path, root: False)
    assert gitexec.resolve_git(repo, str(outside)) == program  # control


def test_spelling_check_on_the_found_path_refuses_on_its_own(tmp_path):
    # A search directory whose name differs from the repository's only in
    # case, and is a symlink elsewhere: the walk reads no name from a
    # directory that looks like the repository and the resolved file is
    # outside, so only the check on the path as found refuses. A
    # case-insensitive disk cannot hold both names, and skips.
    repo, outside = _layout(tmp_path)
    program = _fake_git(outside)
    alias = repo.parent / "Repo"
    _symlink_or_skip(alias, outside)
    assert gitexec.resolve_git(repo, str(alias)) is None
    other = repo.parent / "other"
    _symlink_or_skip(other, outside)
    assert gitexec.resolve_git(repo, str(other)) == os.path.realpath(program)


def test_spelling_layer_ignores_case(tmp_path):
    root = str(tmp_path / "work" / "repo")
    assert gitexec._inside(str(tmp_path / "work" / "Repo" / "git"), root)
    assert gitexec._inside(root, root)
    assert not gitexec._inside(str(tmp_path / "work" / "repo2" / "git"), root)


def test_identity_stat_error_refuses(tmp_path, monkeypatch):
    repo, outside = _layout(tmp_path)
    _fake_git(outside)

    def broken(program: str, root: str) -> bool:
        raise PermissionError("stat refused")

    monkeypatch.setattr(gitexec, "_shares_dir_with", broken)
    assert gitexec.resolve_git(repo, str(outside)) is None


def test_no_trustworthy_git_raises_file_not_found(tmp_path, monkeypatch):
    # The callers' existing fallback (build more) handles FileNotFoundError.
    repo, _ = _layout(tmp_path)
    monkeypatch.setattr(gitexec, "resolve_git", lambda root, path_value=None: None)
    for call in (
        lambda: gitexec.run_git(repo, "rev-parse", "HEAD"),
        lambda: gitexec.diff_commits(repo, "base", "HEAD", "--name-only"),
    ):
        try:
            call()
        except FileNotFoundError:
            continue
        raise AssertionError("ran without a trustworthy git")


def test_planted_git_in_the_repository_falls_back(tmp_path, monkeypatch):
    # End to end: PATH leads to a git inside the checkout. The change list
    # is None (build everything) and the planted program never runs.
    h = Hostile(tmp_path)
    planted_dir = h.dir / "tools"
    planted_dir.mkdir()
    planted = planted_dir / "git"
    planted.write_text(f"#!/bin/sh\ntouch '{h.marker}'\nexit 0\n")
    planted.chmod(0o755)
    monkeypatch.setenv("PATH", os.pathsep.join([str(planted_dir), os.environ["PATH"]]))
    # Negative control: a plain lookup runs the planted git.
    subprocess.run(["git", "status"], cwd=h.dir, check=False)
    assert h.tripped(), "negative control: PATH did not reach the planted git"
    assert get_changed_files(h.dir, "base") is None
    assert not h.tripped(), "the build tool ran a git from inside the repository"


def _two_repositories(tmp_path: Path) -> tuple[Hostile, Hostile]:
    """Two unrelated repositories, ``a/repo`` and ``b/repo``."""
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    return Hostile(tmp_path / "a"), Hostile(tmp_path / "b")


def _plain_git(cwd: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", *args], cwd=cwd, capture_output=True, text=True, check=False
    )
    return result.stdout.strip()


def test_caller_git_dir_cannot_redirect_a_pass(tmp_path, monkeypatch):
    a, b = _two_repositories(tmp_path)
    b.write("code/packages/python/demo/ci.txt", "three\n")
    b.git("commit", "-qam", "b only")
    head_a = a.git("rev-parse", "HEAD")
    head_b = b.git("rev-parse", "HEAD")
    assert head_a != head_b
    monkeypatch.setenv("GIT_DIR", str(b.dir / ".git"))
    # Negative control: the variable does redirect plain git.
    assert _plain_git(a.dir, "rev-parse", "HEAD") == head_b
    result = gitexec.run_git(a.dir, "rev-parse", "HEAD", text=True)
    assert result.stdout.strip() == head_a


def test_caller_index_file_cannot_redirect_a_pass(tmp_path, monkeypatch):
    a, _ = _two_repositories(tmp_path)
    elsewhere = str(tmp_path / "elsewhere-index")
    monkeypatch.setenv("GIT_INDEX_FILE", elsewhere)
    # Negative control: plain git reads (and would write) the other index.
    assert _plain_git(a.dir, "rev-parse", "--git-path", "index") == elsewhere
    result = gitexec.run_git(a.dir, "rev-parse", "--git-path", "index", text=True)
    assert result.stdout.strip() == ".git/index"


def test_caller_work_tree_cannot_redirect_a_pass(tmp_path, monkeypatch):
    a, b = _two_repositories(tmp_path)
    monkeypatch.setenv("GIT_WORK_TREE", str(b.dir))
    # Negative control: plain git takes the other directory as its work tree.
    assert (
        Path(_plain_git(a.dir, "rev-parse", "--show-toplevel")).resolve()
        == b.dir.resolve()
    )
    result = gitexec.run_git(a.dir, "rev-parse", "--show-toplevel", text=True)
    assert Path(result.stdout.strip()).resolve() == a.dir.resolve()


def test_ceiling_stops_at_the_repository_root(tmp_path):
    # A directory that is not a repository must not borrow an enclosing one.
    a, _ = _two_repositories(tmp_path)
    inner = a.dir / "code"
    # Negative control: plain git walks up and finds the enclosing repository.
    assert _plain_git(inner, "rev-parse", "--git-dir") != ""
    result = gitexec.run_git(inner, "rev-parse", "--git-dir", text=True)
    assert result.returncode != 0


def test_runs_the_resolved_program_with_the_built_environment(tmp_path, monkeypatch):
    # The checked file is the file that runs: argv[0] is the resolved path,
    # never a bare "git" that subprocess would look up again (on Windows,
    # starting with the current directory), and env is exactly git_env.
    repo, outside = _layout(tmp_path)
    program = _fake_git(outside)
    monkeypatch.setenv("PATH", str(outside))
    seen = _record_launches(monkeypatch)
    gitexec.run_git(repo, "rev-parse", "HEAD", text=True)
    gitexec.diff_commits(repo, "a", "b", "--name-only", text=True)
    assert seen, "nothing ran"
    for argv, kwargs in seen:
        assert argv[0] == os.path.realpath(program)
        assert kwargs["env"] == gitexec.git_env(repo)


def test_git_env_refuses_a_parent_git_would_split(tmp_path):
    # GIT_CEILING_DIRECTORIES is a ":"- (";"- on Windows) separated list, so
    # a parent spelled with either would stop being a ceiling.
    for name in ("a:b", "a;b"):
        try:
            root = tmp_path / name / "repo"
            root.mkdir(parents=True)
        except OSError:
            continue  # not a legal file name here (Windows ":")
        assert gitexec.git_env(root) is None, name
    plain = tmp_path / "plain" / "repo"
    plain.mkdir(parents=True)
    assert gitexec.git_env(plain) is not None


def test_ceiling_holds_under_a_split_parent(tmp_path):
    # End to end: a root under "a:b" that is not a repository must not borrow
    # the enclosing one. Negative control: plain git walks up and does.
    if sys.platform == "win32":
        skip("':' is not a legal file name on Windows")
    h = Hostile(tmp_path)
    inner = h.dir / "a:b" / "repo"
    inner.mkdir(parents=True)
    assert _plain_git(inner, "rev-parse", "--show-toplevel") != ""
    try:
        result = gitexec.run_git(inner, "rev-parse", "--show-toplevel", text=True)
    except FileNotFoundError:
        return
    raise AssertionError(f"git ran and answered {result.stdout!r}")


def test_windows_resolved_program_must_be_an_exe(tmp_path, monkeypatch):
    # A git.exe on PATH that resolves to a file of another name is refused on
    # Windows, where a .cmd would run through cmd.exe.
    repo, outside = _layout(tmp_path)
    target = tmp_path / "real" / "git.cmd"
    target.parent.mkdir()
    target.write_text("@echo off\n")
    target.chmod(0o755)
    _symlink_or_skip(outside / "git.exe", target)
    monkeypatch.setattr(gitexec.sys, "platform", "win32")
    assert gitexec.resolve_git(repo, str(outside)) is None
    exe = tmp_path / "real" / "git.exe"
    exe.write_text("")
    exe.chmod(0o755)
    (outside / "git.exe").unlink()
    _symlink_or_skip(outside / "git.exe", exe)
    assert gitexec.resolve_git(repo, str(outside)) == os.path.realpath(exe)


def test_the_image_is_named_outright(tmp_path, monkeypatch):
    # executable= sets CreateProcess's application name on Windows, so the
    # command line is never parsed again to choose the program.
    repo, outside = _layout(tmp_path)
    program = _fake_git(outside)
    monkeypatch.setenv("PATH", str(outside))
    seen = _record_launches(monkeypatch)
    gitexec.run_git(repo, "rev-parse", "HEAD", text=True)
    assert seen and seen[0][1]["executable"] == os.path.realpath(program)
