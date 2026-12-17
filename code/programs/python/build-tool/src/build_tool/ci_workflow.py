"""Helpers for classifying CI workflow edits.

The main monorepo CI workflow can change in two very different ways:

1. Toolchain-scoped edits, such as bumping `actions/setup-dotnet` or
   updating the `.NET` verification step. These should only opt the touched
   toolchains into CI verification.
2. Shared CI behavior edits, such as changing the build commands or matrix.
   Those still need a full rebuild because they can affect every package.
"""

from __future__ import annotations

import subprocess
from dataclasses import dataclass
from pathlib import Path

from build_tool.gitexec import diff_commits

CI_WORKFLOW_PATH = ".github/workflows/ci.yml"

# A configuration include pointed at a FIFO can block git forever; past
# this, the patch counts as unreadable and every toolchain is selected.
_DIFF_TIMEOUT_SECONDS = 30

_TOOLCHAIN_MARKERS: dict[str, tuple[str, ...]] = {
    "python": (
        "needs_python",
        "setup-python",
        "python-version",
        "setup-uv",
        "python --version",
        "uv --version",
        "pytest",
        "set up python",
        "install uv",
    ),
    "ruby": (
        "needs_ruby",
        "setup-ruby",
        "ruby-version",
        "bundler",
        "gem install bundler",
        "ruby --version",
        "bundle --version",
        "set up ruby",
        "install bundler",
    ),
    "go": (
        "needs_go",
        "setup-go",
        "go-version",
        "go version",
        "set up go",
    ),
    "typescript": (
        "needs_typescript",
        "setup-node",
        "node-version",
        "npm install -g jest",
        "node --version",
        "npm --version",
        "set up node",
    ),
    "rust": (
        "needs_rust",
        "rust-toolchain",
        "cargo",
        "rustc",
        "tarpaulin",
        "wasm32-unknown-unknown",
        "set up rust",
        "install cargo-tarpaulin",
    ),
    "elixir": (
        "needs_elixir",
        "setup-beam",
        "elixir-version",
        "otp-version",
        "elixir --version",
        "mix --version",
        "set up elixir",
    ),
    "lua": (
        "needs_lua",
        "gh-actions-lua",
        "gh-actions-luarocks",
        "luarocks",
        "lua -v",
        "luaversion",
        "msvc",
        "set up lua",
        "set up luarocks",
        "setup_lua.py",
        "pinned lua",
        "lua_bin",
        "lua-5.4.7",
        "path: .lua",
    ),
    "perl": (
        "needs_perl",
        "cpanm",
        "perl --version",
        "install cpanm",
    ),
    "dart": (
        "needs_dart",
        "setup-dart",
        "dart-lang/setup-dart",
        "dart --version",
        "set up dart",
        "verify dart",
    ),
    "haskell": (
        "needs_haskell",
        "haskell-actions/setup",
        "ghc-version",
        "cabal-version",
        "ghc --version",
        "cabal --version",
        "set up haskell",
    ),
    "java": (
        "needs_java",
        "setup-java",
        "java-version",
        "java --version",
        "temurin",
        "set up jdk",
        "set up gradle",
        "setup-gradle",
        "disable long-lived gradle services",
        "gradle_opts",
        "org.gradle.daemon",
        "org.gradle.vfs.watch",
    ),
    "kotlin": (
        "needs_kotlin",
        "setup-java",
        "java-version",
        "temurin",
        "set up jdk",
        "set up gradle",
        "setup-gradle",
        "disable long-lived gradle services",
        "gradle_opts",
        "org.gradle.daemon",
        "org.gradle.vfs.watch",
    ),
    "dotnet": (
        "needs_dotnet",
        "setup-dotnet",
        "dotnet-version",
        "dotnet --version",
        "set up .net",
    ),
}

_UNSAFE_MARKERS = (
    "./build-tool",
    "build-tool.exe",
    "-detect-languages",
    "-emit-plan",
    "-force",
    "-plan-file",
    "-validate-build-files",
    "actions/checkout",
    "build-plan",
    "cancel-in-progress:",
    "concurrency:",
    "diff-base",
    "download-artifact",
    "event_name",
    "fetch-depth",
    "git fetch origin main",
    "git_ref",
    "is_main",
    "matrix:",
    "permissions:",
    "pr_base_ref",
    "pull_request:",
    "push:",
    "runs-on:",
    "strategy:",
    "upload-artifact",
)


@dataclass(frozen=True)
class CIWorkflowChange:
    toolchains: frozenset[str]
    requires_full_rebuild: bool = False


# The answer when the ci.yml patch cannot be read: build everything.
UNREADABLE_CI_WORKFLOW_CHANGE = CIWorkflowChange(
    toolchains=frozenset(_TOOLCHAIN_MARKERS), requires_full_rebuild=True
)


def analyze_ci_workflow_changes(root: Path, diff_base: str) -> CIWorkflowChange:
    """Read the current ci.yml patch and classify it.

    The caller asks only when ci.yml is in the change list, so an answer
    with no lines to classify cannot be right. When git cannot produce the
    patch (a blob missing from a partial clone, which the hardened git never
    fetches; a timeout; a file header with no hunk), or produces an empty
    one, the answer is the most conservative one this module has: a full
    rebuild, with every toolchain. An unreadable patch must never read as
    "no toolchain changed", nor as a toolchain-only edit, since the edit it
    hides may change shared CI behaviour.
    """
    patch = _get_file_diff(root, diff_base, CI_WORKFLOW_PATH)
    if not patch:
        return UNREADABLE_CI_WORKFLOW_CHANGE
    return analyze_ci_workflow_patch(patch)


# Characters some reader of ci.yml takes as a line break, other than "\n".
_OTHER_LINE_BREAKS = "\r\x0b\x0c\x1c\x1d\x1e\x85\u2028\u2029"


def analyze_ci_workflow_patch(patch: str) -> CIWorkflowChange:
    toolchains: set[str] = set()
    hunk: list[str] = []

    def flush() -> CIWorkflowChange | None:
        nonlocal hunk
        hunk_toolchains, unsafe = _classify_hunk(hunk)
        hunk = []
        if unsafe:
            return CIWorkflowChange(frozenset(), requires_full_rebuild=True)
        toolchains.update(hunk_toolchains)
        return None

    # Lines end at "\n" only, as git ends them; a trailing "\r" (a CRLF
    # checkout of ci.yml) is dropped, as splitlines() dropped it. Any other
    # line-break character inside a line makes the patch unreadable (a full
    # rebuild), because two readers disagree about it:
    #
    #   git, and this loop          one line
    #   YAML (GitHub Actions)       "\r" is a line break, and YAML 1.1
    #                               parsers also break at "\x85", U+2028
    #                               and U+2029
    #   str.splitlines()            all of those, plus "\x0b", "\x0c" and
    #                               "\x1c"-"\x1e"
    #
    # So "+  # note\r  runs-on: x" is a comment to git but may be a shared
    # runs-on edit to Actions, and with splitlines() a fragment such as
    # "diff --git x" read as a file header and hid the lines after it.
    #
    # A file header runs from "diff --git" to the first "@@". Only its lines
    # are skipped: inside a hunk, a removed line "-- x" reads "--- x" and an
    # added line "++ x" reads "+++ x", and those are changes to classify.
    # The patch is for one file, so a second header after a hunk cannot be
    # git's: that is unreadable too.
    in_header = False
    seen_hunk = False
    for raw in patch.split("\n"):
        line = raw[:-1] if raw.endswith("\r") else raw
        if any(char in line for char in _OTHER_LINE_BREAKS):
            return UNREADABLE_CI_WORKFLOW_CHANGE
        if line.startswith("diff --git "):
            if seen_hunk:
                return UNREADABLE_CI_WORKFLOW_CHANGE
            in_header = True
            continue
        if line.startswith("@@"):
            seen_hunk = True
            in_header = False
            result = flush()
            if result is not None:
                return result
            continue
        if in_header:
            continue
        hunk.append(line)

    result = flush()
    if result is not None:
        return result
    return CIWorkflowChange(frozenset(toolchains))


def sorted_toolchains(toolchains: frozenset[str] | set[str]) -> list[str]:
    return sorted(toolchains)


def _classify_hunk(lines: list[str]) -> tuple[set[str], bool]:
    hunk_toolchains: set[str] = set()
    changed_toolchains: set[str] = set()
    changed_lines: list[str] = []

    for line in lines:
        if not line or not _is_diff_line(line):
            continue

        content = line[1:].strip()
        hunk_toolchains.update(_detect_toolchains(content))

        if not _is_changed_line(line):
            continue
        if not content or content.startswith("#"):
            continue

        changed_lines.append(content)
        changed_toolchains.update(_detect_toolchains(content))

    if not changed_lines:
        return set(), False

    resolved_toolchains = changed_toolchains
    if not resolved_toolchains:
        if len(hunk_toolchains) != 1:
            return set(), True
        resolved_toolchains = set(hunk_toolchains)

    for content in changed_lines:
        if _touches_shared_ci_behavior(content):
            return set(), True
        if _detect_toolchains(content):
            continue
        if _is_toolchain_scoped_structural_line(content):
            continue
        return set(), True

    return resolved_toolchains, False


def _detect_toolchains(content: str) -> set[str]:
    found: set[str] = set()
    normalized = content.lower()
    for toolchain, markers in _TOOLCHAIN_MARKERS.items():
        if any(marker in normalized for marker in markers):
            found.add(toolchain)
    return found


def _touches_shared_ci_behavior(content: str) -> bool:
    normalized = content.lower()
    return any(marker in normalized for marker in _UNSAFE_MARKERS)


def _is_toolchain_scoped_structural_line(content: str) -> bool:
    return content.startswith(
        (
            "if:",
            "if ",
            "run:",
            "id:",
            "uses:",
            "shell:",
            "with:",
            "key:",
            "path:",
            "env:",
            "{",
            "}",
            "else",
            "fi",
            "then",
            "printf ",
            "echo ",
            "curl ",
            "brew ",
            "sudo apt-get ",
            "powershell ",
            "call ",
            "cd ",
        )
    )


def _is_diff_line(line: str) -> bool:
    return line.startswith(" ") or _is_changed_line(line)


def _is_changed_line(line: str) -> bool:
    return line.startswith(("+", "-"))


def _get_file_diff(root: Path, diff_base: str, relative_path: str) -> str | None:
    """Return one file's zero-context patch since ``diff_base``, or None.

    The merge base is tried first and the two tips second. ``None`` means
    git gave no usable answer, which callers must not read as "no change".
    diff_commits adds --no-ext-diff and --no-textconv: a patch-mode diff would
    otherwise run diff.external or a textconv driver named by the
    repository's own config (issue #21847).
    """
    for merge_base in (True, False):
        try:
            result = diff_commits(
                root,
                diff_base,
                "HEAD",
                "--unified=0",
                paths=(relative_path,),
                merge_base=merge_base,
                text=True,
                timeout=_DIFF_TIMEOUT_SECONDS,
            )
        except (FileNotFoundError, subprocess.TimeoutExpired):
            return None
        if result.returncode == 0:
            return result.stdout if _is_readable_patch(result.stdout) else None
    return None


def _is_readable_patch(patch: str) -> bool:
    """Whether a patch is empty or carries hunks this module can read.

    A file header (``diff --git``) with no ``@@`` hunk means git described
    the change some other way, for example "Binary files ... differ" or a
    mode change. Classifying that as "no changed lines" would select no
    toolchain for a real edit, so it counts as unreadable.

        ""                                     -> True  (no change)
        "diff --git a/x b/x\n...@@ -1 +1 @@\n" -> True
        "diff --git a/x b/x\nBinary files ..." -> False
    """
    if not patch:
        return True
    return "\n@@ " in patch or patch.startswith("@@ ")
