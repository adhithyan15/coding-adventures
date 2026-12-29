"""Recognise the two publishers and the re-run check by their exact shape.

A ``run:`` script is never executed or interpreted here.  Three shapes are
understood, and anything that merely resembles one makes the workflow
UNRESOLVED:

* ``python3 [-I] code/scripts/deploy_gh_pages.py --publish-dir D
  --destination-dir N``;
* the inline ``git`` publisher that the web-app scaffold generator writes,
  pinned by the SHA-256 of its commands (comments and blank lines ignored), so
  that changing one command forces a review of :mod:`.publisher`;
* the "Refuse a stale re-run" script, in the repository form
  (``git ls-remote origin``) and the generator's (``"$REMOTE_URL"``).
"""

from __future__ import annotations

import hashlib
import re
from collections.abc import Callable, Mapping
from dataclasses import dataclass

from .shell import logical_lines

SECRET_TOKEN = "${{secrets.GITHUB_TOKEN}}"
_JOB_TOKEN = "${{github.token}}"
INLINE_PUBLISHER_SHA256 = (
    "00c0e6256ad3f4ba8961daf40470bbfa42346c95ce8c942c79be01e38ed01d0f"
)

_WORD = r'(?:"\$(?:[A-Z_][A-Z0-9_]*)"|[A-Za-z0-9_][A-Za-z0-9._/-]*)'
_SCRIPT_COMMAND = re.compile(
    r"python3 (?:-I )?code/scripts/deploy_gh_pages\.py"
    rf" --publish-dir (?P<publish>{_WORD}) --destination-dir (?P<destination>{_WORD})"
)
# Words that mean "this script writes the site", however it is spelled.
# Two patterns rather than `git.*push`, which backtracks quadratically.
_GIT = re.compile(r"\bgit\b")
_PUSH = re.compile(r"\bpush\b")

_LS_REMOTE_ORIGIN = ('tip="$(git ls-remote origin refs/heads/main | cut -f1)"',)
_LS_REMOTE_URL = (
    'auth="AUTHORIZATION: basic $(printf \'x-access-token:%s\' "$GH_TOKEN"'
    ' | base64 -w0)"',
    'tip="$(GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=1 '
    'GIT_CONFIG_KEY_0="http.$SERVER_URL/.extraheader" '
    'GIT_CONFIG_VALUE_0="$auth" '
    'git ls-remote "$REMOTE_URL" refs/heads/main | cut -f1)"',
)
_COMPARE = 'if [ "$tip" != "$RUN_SHA" ]; then'
# A double-quoted message that may name the two variables and nothing else.
_MESSAGE = re.compile(r'echo "(?:[^"`$\\]|\$\{(?:RUN_SHA|tip)\})*"')
_ORIGIN_ENV = {"RUN_SHA": "${{github.sha}}"}
_URL_ENV = {
    **_ORIGIN_ENV,
    "GH_TOKEN": _JOB_TOKEN,
    "REMOTE_URL": "${{github.server_url}}/${{github.repository}}.git",
    "SERVER_URL": "${{github.server_url}}",
}


@dataclass(frozen=True)
class PublishSpec:
    variant: str  # script | inline
    publish_dir: str
    destination: str


def command_hash(script: str) -> str:
    """The pin of a script's commands, or ``""`` if they cannot be read."""
    lines = logical_lines(script)
    if lines is None:
        return ""
    return hashlib.sha256("\n".join(lines).encode()).hexdigest()


def _tight(env: Mapping[str, str]) -> dict[str, str]:
    """Expressions without their spaces, so spelling does not matter."""
    return {k: v.replace(" ", "") if "${{" in v else v for k, v in env.items()}


def _safe_destination(text: str) -> bool:
    """What the publisher's own ``destination_path`` accepts, and literal."""
    return all(
        re.fullmatch(r"[A-Za-z0-9._-]+", part)
        and part not in (".", "..")
        and part.lower() != ".git"
        for part in text.split("/")
    )


def _word(word: str, env: Mapping[str, str]) -> str:
    return env.get(word[2:-1], "") if word.startswith('"') else word


def script_publisher(script: str, env: Mapping[str, str]) -> PublishSpec | None:
    lines = logical_lines(script)
    if lines is None or len(lines) != 1 or _tight(env).get("GH_TOKEN") != SECRET_TOKEN:
        return None
    match = _SCRIPT_COMMAND.fullmatch(" ".join(lines[0].split()))
    if not match:
        return None
    # `BASH_ENV`, `PYTHONPATH` and the like run other code with the token, so
    # the step may set the token and what the command names, and nothing else.
    words = (match["publish"], match["destination"])
    if set(env) != {"GH_TOKEN", *(w[2:-1] for w in words if w.startswith('"'))}:
        return None
    publish_dir = _word(match["publish"], env)
    destination = _word(match["destination"], env)
    if "${{" in publish_dir or not publish_dir:
        return None
    if not _safe_destination(destination):
        return None
    return PublishSpec("script", publish_dir, destination)


def inline_publisher(
    script: str, env: Mapping[str, str], pinned: str = INLINE_PUBLISHER_SHA256
) -> PublishSpec | None:
    if command_hash(script) != pinned:
        return None
    tight = _tight(env)
    destination = tight.get("DESTINATION_DIR", "")
    if tight.get("GH_TOKEN") != SECRET_TOKEN or set(env) != {
        "GH_TOKEN",
        "DESTINATION_DIR",
    }:
        return None
    if not _safe_destination(destination):
        return None
    return PublishSpec("inline", "site", destination)


def _search(pattern: re.Pattern, line: str, position: int = 0):
    return pattern.search(line, position)


def looks_like_publisher(script: str, search: Callable = _search) -> bool:
    """A mention of the script, or ``git`` and later ``push`` on one line.

    Each line is scanned at most once for each word.  ``search`` is a
    parameter so that a test can count the scanning.
    """
    lines = logical_lines(script)
    for line in script.split("\n") if lines is None else lines:
        if not line.lstrip(" \t").startswith("#"):
            if "deploy_gh_pages" in line:
                return True
            git = search(_GIT, line)
            if git and search(_PUSH, line, git.end()):
                return True
    return False


def is_rerun_check(script: str, env: Mapping[str, str]) -> bool:
    lines = logical_lines(script)
    if lines is None:
        return False
    for lookup, wanted in (
        (_LS_REMOTE_ORIGIN, _ORIGIN_ENV),
        (_LS_REMOTE_URL, _URL_ENV),
    ):
        head = ("set -euo pipefail", *lookup, _COMPARE)
        if (
            _tight(env) == wanted
            and len(lines) == len(head) + 3
            and lines[: len(head)] == head
            and _MESSAGE.fullmatch(lines[-3])
            and lines[-2:] == ("exit 1", "fi")
        ):
            return True
    return False


# The build and the output check are recognised only in the exact shapes the
# deploy checker requires: `|| true` or an `echo` that merely names the check
# must not count.
_APP = r"code/programs/typescript/(?P<app>[a-z0-9][a-z0-9-]*)"
# The three spellings of "build this app" the deploy workflows use.  Each is the
# whole script: `|| true` or a second command makes it unrecognised.
_BUILD = re.compile(
    rf"\(cd {_APP} && npm run build\)"
    rf"|cd (?P<bare>code/programs/typescript/[a-z0-9][a-z0-9-]*) && npm run build"
    rf"|cd (?P<lines>code/programs/typescript/[a-z0-9][a-z0-9-]*)\nnpm run build"
)
_CHECK_APP = re.compile(rf"cd {_APP}")
_CHECK_LINE = (
    "node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist"
)
_BARE_INSTALL = re.compile(r"npm (?:ci|install)(?: --ignore-scripts)?")
# An install step only installs, so it may mention neither a build nor the check
# except as the name of the package that provides the check.
_INSTALL_LINE = re.compile(
    r"cd (?:code/(?:packages|programs)/typescript/|\.\./)[a-z0-9][a-z0-9-]*"
    r" && npm (?:ci|install)(?: --omit=dev)?(?: --ignore-scripts)?"
)


def built_app(script: str) -> str:
    """The app this script builds, or ``""`` if it is not exactly that."""
    match = _BUILD.fullmatch(script.removesuffix("\n"))
    if not match:
        return ""
    path = match["bare"] or match["lines"]
    return match["app"] or path.rsplit("/", 1)[1]


def checked_app(script: str) -> str:
    """The app whose output this script checks, or ``""``."""
    lines = script.removesuffix("\n").split("\n")
    if len(lines) != 2 or lines[1] != _CHECK_LINE:
        return ""
    match = _CHECK_APP.fullmatch(lines[0])
    return match["app"] if match else ""


def unrecognised_build_or_check(script: str) -> bool:
    """It mentions a build or the check, but in no shape we understand."""
    if "npm run build" not in script and "check-dist" not in script:
        return False
    if built_app(script) or checked_app(script):
        return False
    lines = script.removesuffix("\n").split("\n")
    return not all(_INSTALL_LINE.fullmatch(line) for line in lines)


def installs_only(script: str) -> bool:
    """Nothing but ``cd`` into a package and ``npm install`` there.

    Either one such pair per line, or the two-line ``cd`` then ``npm install``.
    """
    lines = logical_lines(script)
    if not lines:
        return False
    two = (
        len(lines) == 2
        and _CHECK_APP.fullmatch(lines[0]) is not None
        and _BARE_INSTALL.fullmatch(lines[1]) is not None
    )
    return two or all(
        _INSTALL_LINE.fullmatch(
            line[1:-1] if line.startswith("(") and line.endswith(")") else line
        )
        for line in lines
    )
