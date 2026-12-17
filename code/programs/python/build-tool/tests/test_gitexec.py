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
    assert env["GIT_NO_REPLACE_OBJECTS"] == "1"
    # The rest of the environment is inherited.
    assert env["PATH"] == os.environ["PATH"]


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


def _launch_sites(source: str) -> list[int]:
    """Line numbers where a source file could start a program.

    Flags ``subprocess.<anything that is not plain data>``, ``from subprocess
    import <same>``, ``os.system`` / ``os.popen`` / ``os.exec*`` /
    ``os.spawn*`` / ``os.posix_spawn*`` / ``os.fork``, ``pty.spawn``,
    ``asyncio.create_subprocess_*``, and any list or tuple literal whose
    first item is "git". Only names are matched, so an alias
    (``import subprocess as sp``) is flagged at its import.
    """
    found = []
    for node in ast.walk(ast.parse(source)):
        if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name):
            module, name = node.value.id, node.attr
            if (
                (module == "subprocess" and name not in _SUBPROCESS_DATA)
                or (module == "os" and name.startswith(_OS_LAUNCH_PREFIXES))
                or (module == "pty" and name == "spawn")
                or (module == "asyncio" and name.startswith("create_subprocess"))
            ):
                found.append(node.lineno)
        elif isinstance(node, ast.ImportFrom) and node.module in (
            "subprocess",
            "os",
            "pty",
            "asyncio",
        ):
            for alias in node.names:
                if (
                    (node.module == "subprocess" and alias.name not in _SUBPROCESS_DATA)
                    or (
                        node.module == "os"
                        and alias.name.startswith(_OS_LAUNCH_PREFIXES)
                    )
                    or (node.module == "pty" and alias.name == "spawn")
                    or (
                        node.module == "asyncio"
                        and alias.name.startswith("create_subprocess")
                    )
                ):
                    found.append(node.lineno)
        elif isinstance(node, ast.Import):
            for alias in node.names:
                if alias.name == "subprocess" and alias.asname not in (
                    None,
                    "subprocess",
                ):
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


_FETCH_REFUSED = ("lazy fetching disabled", "not allowed")


def _partial_clone_with_trapped_upload_pack(tmp_path: Path) -> Hostile:
    h = Hostile(tmp_path)
    tree = h.git("rev-parse", "HEAD:code/packages/python/demo")
    h.claim_partial_clone(str(h.dir))
    h.git("config", "remote.origin.uploadpack", str(h.trap))
    h.git("config", "protocol.file.allow", "always")
    h.drop_object(tree)
    h.plain("diff", "--name-only", "base...HEAD", "--")
    assert h.tripped(), "negative control: a plain diff did not lazy-fetch"
    return h


def test_no_lazy_fetch_runs_upload_pack(tmp_path):
    h = _partial_clone_with_trapped_upload_pack(tmp_path)
    # The diff cannot complete without the tree, and the fallback is the
    # empty list (the caller then uses the hash cache); nothing was fetched.
    assert get_changed_files(h.dir, "base") == []
    assert not h.tripped(), "the build tool's git lazy-fetched, running upload-pack"
    assert _get_file_diff(h.dir, "base", "code/packages/python/demo/ci.txt") is None
    assert not h.tripped()
    # And it failed because the fetch was refused, not for another reason.
    result = gitexec.run_git(
        h.dir, "diff", "--name-only", "base...HEAD", "--", text=True
    )
    assert result.returncode != 0
    assert any(reason in result.stderr for reason in _FETCH_REFUSED), result.stderr
    assert not h.tripped()


def test_each_fetch_layer_holds_on_its_own(tmp_path):
    # GIT_NO_LAZY_FETCH needs git 2.44 (or a backport); an empty
    # GIT_ALLOW_PROTOCOL works on every git. Each must refuse alone.
    h = _partial_clone_with_trapped_upload_pack(tmp_path)
    layers = {
        "GIT_NO_LAZY_FETCH": "lazy fetching disabled",
        "GIT_ALLOW_PROTOCOL": "not allowed",
    }
    saved = dict(gitexec.HARDENED_ENV)
    try:
        for kept, reason in layers.items():
            gitexec.HARDENED_ENV.clear()
            gitexec.HARDENED_ENV.update(saved)
            for other in layers:
                if other != kept:
                    del gitexec.HARDENED_ENV[other]
            result = gitexec.run_git(
                h.dir, "diff", "--name-only", "base...HEAD", "--", text=True
            )
            if (
                kept == "GIT_NO_LAZY_FETCH"
                and "lazy fetching disabled" not in result.stderr
            ):
                # This git predates GIT_NO_LAZY_FETCH: then only the
                # protocol layer protects it, which the next pass checks.
                h.tripped()
                continue
            assert result.returncode != 0
            assert reason in result.stderr, f"{kept} alone: {result.stderr}"
            assert not h.tripped(), f"{kept} alone did not stop upload-pack"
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
            result = gitexec.run_git(
                h.dir,
                "diff",
                "--unified=0",
                "base...HEAD",
                "--",
                "code/packages/python/demo/ci.txt",
                text=True,
            )
            assert any(r in result.stderr for r in _FETCH_REFUSED), result.stderr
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
        assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild, key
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
        assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild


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
    assert analyze_ci_workflow_changes(h.dir, "base").requires_full_rebuild
