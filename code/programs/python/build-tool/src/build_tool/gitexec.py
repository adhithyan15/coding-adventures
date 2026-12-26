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

The environment is built from nothing (issue #22382), not inherited: a
caller's ``GIT_DIR``, ``GIT_WORK_TREE``, ``GIT_INDEX_FILE``,
``GIT_CONFIG_PARAMETERS`` or ``GIT_EXEC_PATH`` cannot redirect a pass or
start a program. It holds exactly::

    GIT_CONFIG_NOSYSTEM=1      skip /etc/gitconfig
    GIT_CONFIG_GLOBAL=/dev/null
                               skip ~/.gitconfig
    GIT_PAGER=cat              never start a pager
    LC_ALL=C                   untranslated messages, byte-order sorting
    GIT_CEILING_DIRECTORIES=<parent of the repository root>
                               git never walks above the root looking for
                               a repository: a root that is not one fails,
                               and the caller builds more
    GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
    GIT_ALLOW_PROTOCOL=        (empty) no transport at all, which also stops
                               older gits; repository config cannot widen it
    GIT_TERMINAL_PROMPT=0      never wait for a password
    GIT_OPTIONAL_LOCKS=0       do not write the index while reading
    GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
    GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
                               which would move the merge base forward and
                               hide committed changes from the change list
    GIT_TEST_COMMIT_GRAPH=0    the commit-graph stays off over
                               core.commitGraph
    SYSTEMROOT                 on Windows only, copied from the build
                               tool's own environment: Windows sockets and
                               crypto need it, and Go's os/exec adds it the
                               same way for the Go build tool's git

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

Neither the system nor the user's global configuration is read, so the
operator's ``safe.directory`` is not either: a checkout owned by another
user makes git refuse, and the caller builds more. This matches the Go
build tool (#22197, #22381).

Which git
---------

``resolve_git`` finds git on ``PATH`` itself, only in absolute ``PATH``
entries (``subprocess`` on Windows, and ``shutil.which``, would also search
the current directory, which is usually the repository root), and only
``git.exe`` on Windows (a ``.bat`` or ``.cmd`` would run through
``cmd.exe``). It runs the file with every symlink resolved, and refuses a
git inside the repository being built: a checked-in or planted ``git``
would otherwise answer questions about its own repository. The inside check
has three layers, and any one saying "inside" refuses. "The repository"
is every enclosing work tree, not the root alone (see
``_repositories_above``): a submodule, a nested worktree or a ``--root``
subdirectory leaves no part of the outer checkout trusted.

1. Spellings, case ignored: the program as found and as resolved, against
   the root as given and as resolved, compared on whole path components
   (``/work/repo2`` is not inside ``/work/repo``).
2. Resolved paths: ``os.path.realpath(strict=True)`` follows every symlink
   and junction; on Windows it also expands 8.3 short names.
3. Identity: the resolved program and each directory above it are compared
   with the root by ``os.stat`` (device and inode; volume serial and file
   index on Windows), which sees through case-insensitive file systems,
   Unicode normalisation and bind mounts.

Every step that cannot answer refuses. With no trustworthy git, ``run_git``
and ``diff_commits`` raise ``FileNotFoundError``, exactly as when git is
not installed, and every caller already falls back to building more.

Out of scope, as for Go: a hard link to a file in the repository placed
outside it, and a directory on the resolved path swapped for a symlink
between the check and the start. Both need write access outside the
checkout.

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
import stat
import subprocess
import sys
from dataclasses import dataclass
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
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": _NULL_DEVICE,
    "GIT_PAGER": "cat",
    # Untranslated messages and byte-order sorting, so what a caller reads
    # back does not depend on the operator's language (as the Go adapter).
    "LC_ALL": "C",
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


_CEILING = "GIT_CEILING_DIRECTORIES"
_CEILING_SEPARATORS = (":", ";")

# The one variable copied from the build tool's own environment, on Windows
# only (see the module docstring).
_WINDOWS_KEPT = "SYSTEMROOT"


def git_env(repo_root: Path | str) -> dict[str, str] | None:
    """Return the environment git runs with in ``repo_root``, or None.

    Built from nothing: HARDENED_ENV, the ceiling above the resolved root,
    and on Windows SYSTEMROOT. None when the root cannot be resolved, is a
    file-system root (there is nothing above it to stop at), or has a parent
    holding ":" or ";" (git would split the ceiling there).

        git_env("/work/repo")
        -> {"GIT_CONFIG_NOSYSTEM": "1", ..., "GIT_CEILING_DIRECTORIES": "/work"}
    """
    try:
        root = os.path.realpath(os.path.abspath(repo_root), strict=True)
    except (OSError, ValueError):
        return None
    parent = os.path.dirname(root)
    if parent == root:
        return None
    # Git splits GIT_CEILING_DIRECTORIES at ":" (";" on Windows) and drops
    # relative pieces, so a parent holding either would silently stop being
    # a ceiling: /work/a:b reads as "/work/a" and "b". Refuse both on every
    # platform, after the drive ("C:"), as the Go adapter's parentDir does.
    if any(c in os.path.splitdrive(parent)[1] for c in _CEILING_SEPARATORS):
        return None
    env = dict(HARDENED_ENV)
    env[_CEILING] = parent
    if sys.platform == "win32":
        kept = os.environ.get(_WINDOWS_KEPT)
        if kept:
            env[_WINDOWS_KEPT] = kept
    return env


@dataclass(frozen=True)
class HostGit:
    """The git to run for one repository: its resolved path and environment."""

    program: str
    env: dict[str, str]


def _candidates() -> tuple[str, ...]:
    """The file names git may have in a PATH directory on this platform."""
    return ("git.exe",) if sys.platform == "win32" else ("git",)


def _look_path(path_value: str | None) -> str | None:
    """Find git in the absolute entries of ``path_value`` (default: PATH).

    Unlike ``shutil.which``, never searches the current directory and
    skips relative entries ("", ".", "bin"): either would find a git in
    whatever directory the build tool happens to run in.
    """
    if path_value is None:
        path_value = os.environ.get("PATH", "")
    for entry in path_value.split(os.pathsep):
        if not entry or not os.path.isabs(entry):
            continue
        for name in _candidates():
            candidate = os.path.join(entry, name)
            if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
                return candidate
    return None


def _inside(path: str, directory: str) -> bool:
    """Whether ``path`` is ``directory`` or under it, by spelling.

    Whole path components, case ignored everywhere (refusing a git that only
    looks inside is the safe mistake)::

        /work/repo/tools/git   /work/repo   True
        /work/Repo/git         /work/repo   True   (case ignored)
        /work/repo2/git        /work/repo   False  (a sibling)
        /usr/bin/git           /work/repo   False
    """
    p = os.path.normcase(os.path.normpath(path)).casefold()
    d = os.path.normcase(os.path.normpath(directory)).casefold()
    sep = os.sep
    return p == d or p.startswith(d.rstrip(sep) + sep)


def _shares_dir_with(program: str, root: str) -> bool:
    """Whether ``program``, or a directory above it, IS ``root`` (by stat).

    An ``OSError`` from any stat propagates, and the caller refuses.
    """
    root_stat = os.stat(root)
    current = program
    while True:
        if os.path.samestat(os.stat(current), root_stat):
            return True
        parent = os.path.dirname(current)
        if parent == current:
            return False
        current = parent


def _repositories_above(start: str) -> list[str]:
    """Every work tree holding ``start`` (absolute), innermost first.

    A directory is a work tree when it has a ``.git`` entry: a directory,
    or the file a submodule or linked worktree has. ``start`` alone when
    none has one. The repository being built can be nested (a submodule, a
    worktree inside another checkout, a ``--root`` subdirectory), and a
    build step there can write the outer checkout too, so a git in any of
    them is refused. The same walk as the TypeScript tool's
    ``repositoriesAbove``.

        /work/outer/.git, /work/outer/sub/.git  (start /work/outer/sub)
        -> ["/work/outer/sub", "/work/outer"]
        /work/plain                             (no .git above it)
        -> ["/work/plain"]
    """
    found = []
    directory = start
    while True:
        # exists() follows symlinks and answers False on an error, so a
        # dangling ".git" link marks nothing.
        if os.path.exists(os.path.join(directory, ".git")):
            found.append(directory)
        parent = os.path.dirname(directory)
        if parent == directory:
            break
        directory = parent
    return found or [start]


# _MAX_SYMLINK_HOPS bounds _walks_outside, as the kernel bounds a lookup
# (Linux allows 40).
_MAX_SYMLINK_HOPS = 40


def _split_path(path: str) -> list[str]:
    """The names in ``path``, split only at this platform's separators.

    On POSIX a backslash is an ordinary character in a name.
    """
    separators = os.sep + (os.altsep or "")
    return [name for name in re.split("[" + re.escape(separators) + "]", path) if name]


# Verbatim targets _plain_target can rewrite as the same plain path: a drive,
# or a UNC server and share.  Anything else under a verbatim or device prefix
# (GLOBALROOT, Volume{guid}, a bare UNC, \\.\ devices) names something a
# plain spelling cannot, and refuses.
_VERBATIM_PREFIXES = ("\\\\?\\", "\\??\\")
_VERBATIM_DRIVE = re.compile(r"\A[A-Za-z]:\\")
_VERBATIM_UNC = re.compile(r"\AUNC\\([^\\]+)\\([^\\]+)(?=\\|\Z)", re.IGNORECASE)
_DEVICE_PREFIX = "\\\\.\\"

# Names Win32 rewrites but a verbatim path takes literally (CON, NUL, COM1...).
_DOS_DEVICES = frozenset(
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
    + [f"COM{i}" for i in range(1, 10)]
    + [f"LPT{i}" for i in range(1, 10)]
    + [f"{dev}{digit}" for dev in ("COM", "LPT") for digit in "\u00b9\u00b2\u00b3"]
)

# Characters no component of a plain path may hold: a stream separator, or a
# wildcard the kernel and Win32 treat differently.
_NAME_FORBIDDEN = frozenset(":?*/")


def _plain_target(target: str, windows: bool | None = None) -> str | None:
    r"""A symlink target without Windows' verbatim prefix, or None to refuse.

    On Windows ``os.readlink`` returns an absolute link's target spelled
    ``\\?\C:\...`` (or ``\\?\UNC\server\...``).  The walk compares spellings
    with the root as ``os.path.realpath`` writes it, ``C:\...``, so the
    prefix is dropped when the plain spelling names the same file::

        \\?\C:\work\repo           -> C:\work\repo
        \\?\UNC\server\share\x     -> \\server\share\x
        \??\C:\work\repo           -> C:\work\repo   (the NT form)

    The kernel takes a verbatim path literally, while a plain one is
    normalised, so the walk refuses (None) whatever the two would read
    differently: any other verbatim or device form (``\\?\Volume{...}``,
    ``\\?\GLOBALROOT\...``, ``\\?\UNC`` alone, ``\\.\...``), and a
    component (the UNC server and share included) that is empty, ``.`` or
    ``..``, ends in a dot or space, holds ``/``, ``:``, ``?`` or ``*``, or is
    a DOS device name (``NUL``, ``COM1.txt``, ``nul .txt``, ``COM\u00b9``).

    Anywhere else a backslash is part of a name and nothing changes.
    """
    if windows is None:
        windows = sys.platform == "win32"
    if not windows:
        return target
    if target.startswith(_DEVICE_PREFIX):
        return None
    prefix = next((p for p in _VERBATIM_PREFIXES if target.startswith(p)), None)
    if prefix is None:
        return target
    rest = target[len(prefix) :]
    if _VERBATIM_DRIVE.match(rest):
        plain, names = rest, rest[3:]
    else:
        unc = _VERBATIM_UNC.match(rest)
        if unc is None:
            return None
        plain, names = "\\\\" + rest[4:], rest[4:]
    for name in names.split("\\") if names else []:
        stem = name.split(".", 1)[0].rstrip(" ").upper()
        if (
            name in ("", ".", "..")
            or name[-1] in ". "
            or _NAME_FORBIDDEN.intersection(name)
            or stem in _DOS_DEVICES
        ):
            return None
    # Backstop: the plain spelling must not itself be a device or verbatim
    # form (every component was checked above, so this should not happen).
    if plain.startswith((_DEVICE_PREFIX, *_VERBATIM_PREFIXES)):
        return None
    return plain


def _walks_outside(path: str, inside) -> bool:
    """Whether resolving ``path`` reads every name from outside the root.

    The path is resolved as the kernel resolves it, one name and one
    symlink hop at a time, and ``inside(directory)`` must be false for every
    directory a name is read from and for the file reached. A symlink is a
    name read from its directory, so a hop through the repository is seen
    even when the chain ends outside it::

        /x/link -> /work/repo, PATH /x/link/out, /work/repo/out -> /tmp
          reads "out" from /work/repo                         -> False
        /opt/bin/git -> /work/repo/tools/git -> /tmp/x
          reads "git" from /work/repo/tools                   -> False
        /usr/bin/git (no links)                               -> True

    Anything it cannot follow hop by hop refuses: an ``OSError``, too many
    hops, a Windows reparse point that is not a symlink (a junction), or a
    drive-relative target such as ``C:foo``. ``inside`` may raise
    ``OSError``; the caller refuses then too.
    """
    drive, rest = os.path.splitdrive(path)
    resolved = drive + os.sep
    pending = _split_path(rest)
    hops = 0
    while pending:
        name = pending.pop(0)
        if name == ".":
            continue
        if name == "..":
            # resolved holds no symlinks, so its parent is the real one.
            resolved = os.path.dirname(resolved)
            continue
        # Cygwin and MSYS are POSIX layers whose path layer still treats a
        # backslash as a separator: such a name would cross directories the
        # walk never checks, so it refuses.
        if "\\" in name and sys.platform in ("cygwin", "msys"):
            return False
        if inside(resolved):
            return False
        candidate = os.path.join(resolved, name)
        info = os.lstat(candidate)
        if stat.S_ISLNK(info.st_mode):
            hops += 1
            if hops > _MAX_SYMLINK_HOPS:
                return False
            target = _plain_target(os.readlink(candidate))
            if target is None:
                return False  # a verbatim form with no plain spelling
            target_drive, target_rest = os.path.splitdrive(target)
            # Tested by hand, not with isabs: on Windows, Python 3.12 calls
            # a rooted "\foo" absolute, but it lives on the link's drive.
            rooted = target_rest[:1] in (os.sep, os.altsep or os.sep)
            if target_drive and rooted:
                resolved = target_drive + os.sep
            elif target_drive:
                return False  # C:foo: relative to a drive's current directory
            elif rooted:
                resolved = os.path.splitdrive(resolved)[0] + os.sep
            pending[:0] = _split_path(target_rest)
        elif getattr(info, "st_reparse_tag", 0):
            return False  # a junction or other reparse point
        else:
            resolved = candidate
    return not inside(resolved)


def resolve_git(repo_root: Path | str, path_value: str | None = None) -> str | None:
    """Return the git to run for ``repo_root``, symlinks resolved, or None.

    None when no git is on PATH, when any path cannot be resolved, or when
    git lies inside the repository (see "Which git" above).

        PATH has /usr/bin/git, repo is /work/repo        -> "/usr/bin/git"
        PATH has /work/repo/tools (holds git)            -> None
        /opt/bin/git is a symlink to /work/repo/git      -> None
    """
    found = _look_path(path_value)
    if found is None:
        return None
    try:
        spelled = os.path.abspath(found)
        program = os.path.realpath(spelled, strict=True)
        # Where the found file lives, its directory's symlinks resolved: a
        # PATH entry that reaches the checkout through an alias outside it,
        # its git a symlink out again, is still a file in the checkout.
        home = os.path.realpath(os.path.dirname(spelled), strict=True)
        given_root = os.path.abspath(repo_root)
        root = os.path.realpath(given_root, strict=True)
        # Every enclosing work tree, found from the resolved root (compared
        # by spelling and identity) and from the root as given (spelling
        # only: a PATH entry written through the same alias is inside).
        roots = _repositories_above(root)
        spellings = roots + _repositories_above(given_root)

        def spelled_inside(path: str) -> bool:
            return any(_inside(path, d) for d in spellings)

        def same_as_inside(path: str) -> bool:
            return any(_shares_dir_with(path, r) for r in roots)

        if any(spelled_inside(p) for p in (spelled, program, home)):
            return None
        if same_as_inside(program) or same_as_inside(home):
            return None

        # Every directory the lookup reads a name from, one hop at a time:
        # a chain through the repository that ends outside was still chosen
        # by the repository.
        def inside_root(directory: str) -> bool:
            return spelled_inside(directory) or same_as_inside(directory)

        if not _walks_outside(spelled, inside_root):
            return None
    except (OSError, ValueError):
        return None
    # The name checked on PATH was git.exe, but a symlink can resolve to a
    # file with another name. Windows would append ".exe" to a name without
    # one, or run a .bat/.cmd through cmd.exe, so the resolved file must
    # itself be an .exe.
    if sys.platform == "win32" and not os.path.normcase(program).endswith(".exe"):
        return None
    return program


def host_git(repo_root: Path | str) -> HostGit:
    """Resolve git and its environment for ``repo_root``.

    Raises ``FileNotFoundError`` when there is no trustworthy git, the same
    error ``subprocess`` raises when git is not installed, so every caller's
    existing fallback (build more) applies.
    """
    program = resolve_git(repo_root)
    env = git_env(repo_root)
    if program is None or env is None:
        raise FileNotFoundError("no trustworthy git for this repository")
    return HostGit(program, env)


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


def _resolve_commit(
    git: HostGit, cwd: Path, revision: str, timeout: float | None
) -> str | None:
    """Return the commit id ``revision`` names, or None.

    ``^{commit}`` refuses anything but a commit, and, appended to every
    revision, already keeps one spelled like an option ("-G",
    "--default=HEAD") from matching an option on git 2.43.
    ``--end-of-options`` is a second layer for gits that parse options
    differently; no test can isolate it while the suffix is there.
    """
    result = _run(
        git,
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
    git = host_git(cwd)
    base_id = _resolve_commit(git, cwd, base, timeout)
    head_id = _resolve_commit(git, cwd, head, timeout)
    if base_id is None or head_id is None:
        return subprocess.CompletedProcess(
            [], 128, "" if text else b"", "unresolved revision"
        )
    if merge_base:
        found = _run(
            git, cwd, "merge-base", base_id, head_id, timeout=timeout, text=True
        )
        base_id = found.stdout.strip()
        if found.returncode != 0 or not _OBJECT_ID.fullmatch(base_id):
            return subprocess.CompletedProcess(
                [], 128, "" if text else b"", "no merge base"
            )
    return _run(
        git,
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
    ``FileNotFoundError`` when there is no trustworthy git (none on PATH,
    or one inside the repository: see host_git) and
    ``subprocess.TimeoutExpired`` when ``timeout`` passes, exactly as
    ``subprocess.run`` does; callers decide how to fall back.
    """
    if subcommand not in _OBJECT_ONLY_SUBCOMMANDS:
        raise ValueError(
            f"run_git: {subcommand!r} is not allowed; diffs use diff_commits"
        )
    return _run(host_git(cwd), cwd, subcommand, *args, timeout=timeout, text=text)


def _run(
    git: HostGit,
    cwd: Path,
    subcommand: str,
    *args: str,
    timeout: float | None,
    text: bool,
) -> subprocess.CompletedProcess:
    """Start git, read its output with a bound, and return the result.

    This is ``subprocess.run(..., timeout=timeout)`` with one difference.
    When the timeout passes, ``run`` kills git and then, on Windows only,
    calls ``communicate()`` again with no timeout to collect what is left.
    A process git started (a hook, a helper) can inherit the pipes and
    hold them open after git is gone, and that second read waits for as
    long as it lives. Here every platform does what ``run`` does on POSIX:
    kill git, reap it, and raise ``TimeoutExpired`` without reading again.

        git answers in time          -> CompletedProcess (any exit code)
        git, or a pipe, outlasts it  -> kill, reap, raise TimeoutExpired
        output missing (a reader     -> CompletedProcess, exit code 128
          thread failed, Windows)

    ``communicate(timeout)`` covers the reads as well as the wait, so a
    pipe held open after git exits also ends in ``TimeoutExpired``, never
    in a short answer.
    """
    argv = [git.program, *git_args(subcommand, *args)]
    # Not a with block: on the timeout path its exit would close the pipes,
    # and on Windows communicate's reader threads hold each pipe's lock
    # while blocked in read, so that close would wait for the process
    # holding the pipe, the very wait this function exists to avoid.
    # communicate closes both pipes itself once it has read them to the end.
    process = subprocess.Popen(
        argv,
        # The image to start, named outright: on Windows, without it the
        # command line is parsed again to choose the program.
        executable=git.program,
        cwd=cwd,
        env=git.env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=text,
    )
    try:
        stdout, stderr = process.communicate(timeout=timeout)
    except BaseException:
        # A timeout, or anything else (an interrupt, say): git must not
        # outlive the call. Reaping it is bounded once it is killed. The
        # pipes are not read again (see above).
        process.kill()
        process.wait()
        if sys.platform != "win32":
            # POSIX reads in this thread, so no other thread holds the
            # pipes' locks and closing cannot block. On Windows the reader
            # threads close them once the holder lets go.
            for pipe in (process.stdout, process.stderr):
                if pipe is not None:
                    pipe.close()
        raise
    if stdout is None or stderr is None:
        # On Windows, a reader thread that failed (a decode error, say)
        # leaves its output as None even when git exited 0. That is no
        # answer, so it is reported as a failure here, not left to each
        # caller to notice.
        empty = "" if text else b""
        return subprocess.CompletedProcess(argv, 128, empty, "output was not read")
    return subprocess.CompletedProcess(argv, process.returncode, stdout, stderr)
