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
"""

from __future__ import annotations

import ast
import os
import shutil
import socket
import subprocess
import sys
import threading
from pathlib import Path

from _harness import skip

from build_tool import gitexec
from build_tool.ci_workflow import (
    _TOOLCHAIN_MARKERS,
    CI_WORKFLOW_PATH,
    _get_file_diff,
    analyze_ci_workflow_changes,
)
from build_tool.gitdiff import get_changed_files

SRC = Path(__file__).resolve().parent.parent / "src" / "build_tool"

# =========================================================================
# 1. Arguments and environment
# =========================================================================

GLOBAL = [
    "--no-pager",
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
]


def test_git_args_diff_gets_diff_hardening():
    assert gitexec.git_args("diff", "--name-only", "a...b", "--") == [
        *GLOBAL,
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--submodule=short",
        "--name-only",
        "a...b",
        "--",
    ]


def test_git_args_other_subcommands_get_global_hardening_only():
    assert gitexec.git_args("ls-files", "-z") == [*GLOBAL, "ls-files", "-z"]


def test_git_env_overrides_inherited_values(monkeypatch):
    monkeypatch.setenv("GIT_ALLOW_PROTOCOL", "file:https:ext")
    monkeypatch.setenv("GIT_NO_LAZY_FETCH", "0")
    monkeypatch.setenv("GIT_TERMINAL_PROMPT", "1")
    env = gitexec.git_env()
    assert env["GIT_NO_LAZY_FETCH"] == "1"
    assert env["GIT_ALLOW_PROTOCOL"] == ""
    assert env["GIT_TERMINAL_PROMPT"] == "0"
    assert env["GIT_OPTIONAL_LOCKS"] == "0"
    # The rest of the environment is inherited.
    assert env["PATH"] == os.environ["PATH"]


# =========================================================================
# 2. Ratchet: one door
# =========================================================================


def _direct_git_calls(source: str) -> list[int]:
    """Line numbers of list or tuple literals whose first item is "git".

    Every way this tool starts a program passes the command as a list, so a
    literal ``["git", ...]`` (or tuple) is a direct git call.
    """
    found = []
    for node in ast.walk(ast.parse(source)):
        if isinstance(node, (ast.List, ast.Tuple)) and node.elts:
            first = node.elts[0]
            if isinstance(first, ast.Constant) and first.value == "git":
                found.append(node.lineno)
    return found


def test_ratchet_detects_a_planted_direct_call():
    # Negative control for the ratchet itself.
    planted = 'import subprocess\nsubprocess.run(["git", "diff"])\n'
    assert _direct_git_calls(planted) == [2]


def test_no_source_file_but_gitexec_starts_git():
    checked = 0
    offenders = []
    for path in sorted(SRC.rglob("*.py")):
        checked += 1
        if path.name == "gitexec.py":
            continue
        for line in _direct_git_calls(path.read_text(encoding="utf-8")):
            offenders.append(f"{path.name}:{line}")
    assert checked > 10, f"walked only {checked} files"
    assert offenders == [], f"start git through gitexec.run_git: {offenders}"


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
    # A command that reads the working tree, through the hardened door.
    result = gitexec.run_git(h.dir, "diff", "--name-only")
    assert result.returncode == 0
    assert not h.tripped(), "the hardened git ran core.fsmonitor"
    assert get_changed_files(h.dir, "base") == [
        "code/packages/python/demo/BUILD",
        "code/packages/python/demo/ci.txt",
    ]
    assert not h.tripped()


# =========================================================================
# 4. No fetch
# =========================================================================


def test_no_lazy_fetch_runs_upload_pack(tmp_path):
    h = Hostile(tmp_path)
    tree = h.git("rev-parse", "HEAD:code/packages/python/demo")
    h.claim_partial_clone(str(h.dir))
    h.git("config", "remote.origin.uploadpack", str(h.trap))
    h.git("config", "protocol.file.allow", "always")
    h.drop_object(tree)
    h.plain("diff", "--name-only", "base...HEAD", "--")
    assert h.tripped(), "negative control: a plain diff did not lazy-fetch"
    # The diff cannot complete without the tree, and the fallback is the
    # empty list (the caller then uses the hash cache); nothing was fetched.
    assert get_changed_files(h.dir, "base") == []
    assert not h.tripped(), "the build tool's git lazy-fetched, running upload-pack"
    assert _get_file_diff(h.dir, "base", "code/packages/python/demo/ci.txt") is None
    assert not h.tripped()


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
    assert not change.requires_full_rebuild
    assert change.toolchains == frozenset(_TOOLCHAIN_MARKERS)
