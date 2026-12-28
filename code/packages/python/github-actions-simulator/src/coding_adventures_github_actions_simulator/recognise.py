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
from collections.abc import Mapping
from dataclasses import dataclass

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
_PUBLISH_HINT = re.compile(r"deploy_gh_pages|\bgit\b[^\n]*\bpush\b")

_LS_REMOTE_ORIGIN = ('tip="$(git ls-remote origin refs/heads/main | cut -f1)"',)
_LS_REMOTE_URL = (
    'auth="AUTHORIZATION: basic $(printf \'x-access-token:%s\' "$GH_TOKEN"'
    ' | base64 -w0)"',
    'tip="$(GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=1 '
    'GIT_CONFIG_KEY_0="http.$SERVER_URL/.extraheader" '
    'GIT_CONFIG_VALUE_0="$auth" \\',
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


def commands(script: str) -> list[str]:
    lines = [line.strip() for line in script.splitlines()]
    return [line for line in lines if line and not line.startswith("#")]


def command_hash(script: str) -> str:
    return hashlib.sha256("\n".join(commands(script)).encode()).hexdigest()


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
    lines = commands(script.replace("\\\n", " "))
    if len(lines) != 1 or _tight(env).get("GH_TOKEN") != SECRET_TOKEN:
        return None
    match = _SCRIPT_COMMAND.fullmatch(" ".join(lines[0].split()))
    if not match:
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


def looks_like_publisher(script: str) -> bool:
    return _PUBLISH_HINT.search("\n".join(commands(script))) is not None


def is_rerun_check(script: str, env: Mapping[str, str]) -> bool:
    lines = commands(script)
    for lookup, wanted in (
        (_LS_REMOTE_ORIGIN, _ORIGIN_ENV),
        (_LS_REMOTE_URL, _URL_ENV),
    ):
        head = ["set -euo pipefail", *lookup, _COMPARE]
        if (
            _tight(env) == wanted
            and len(lines) == len(head) + 3
            and lines[: len(head)] == head
            and _MESSAGE.fullmatch(lines[-3])
            and lines[-2:] == ["exit 1", "fi"]
        ):
            return True
    return False
