#!/usr/bin/env python3
"""Create or update one GitHub Release with the ``gh`` CLI. First-party code only.

Why this exists
===============

A release step runs with a ``contents: write`` token and handles the very files
users download. A third-party action there (we used to use
``softprops/action-gh-release``) is code somebody else can change, sitting on the
path into our shipped artifacts. This script is the replacement: the only other
programs involved are Python and ``gh``, both preinstalled on the runner.

What it does
============

It reproduces what the old action did for the inputs our workflows passed:

======================  =====================================================
Release for the tag     Behaviour
======================  =====================================================
does not exist          ``gh release create`` with the files. ``gh`` creates a
                        draft, uploads, then publishes (unless ``--draft``), so
                        a half-uploaded release is never public.
exists, not immutable   update title and notes, ``gh release upload --clobber``
(a re-run)              (same-named assets are replaced), then publish it if it
                        was still a draft and ``--draft`` was not asked for. A
                        published release is never turned back into a draft.
published and immutable fail before changing anything
======================  =====================================================

This repository has immutable releases enabled, so re-running a workflow whose
release is already published fails: its assets cannot be replaced. Publish a new
tag instead. A re-run only repairs a release that is still a draft.

Inputs
======

Everything that could carry hostile text (tag, title, notes, commit) comes in
through environment variables, never through the shell command line:

* ``RELEASE_TAG`` (required), ``RELEASE_BODY``, ``RELEASE_NAME``,
  ``RELEASE_TARGET`` (commit for a tag that does not exist yet);
* ``GITHUB_REPOSITORY`` and ``GH_TOKEN``.

The positional arguments are file globs written by the workflow author, e.g.
``'release-assets/*'``. Only regular files match; a pattern matching nothing is
a warning, or an error with ``--fail-on-unmatched-files``.

``gh`` is injected as a function (``run_gh``) so tests can record the calls
without a network and without replacing anything in another module.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import subprocess
import sys
import tempfile
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

#: Runs ``gh`` with these arguments and returns the finished process.
GhRunner = Callable[[Sequence[str]], "subprocess.CompletedProcess[str]"]


class ReleaseError(Exception):
    """The release cannot be published safely; nothing further is attempted."""


@dataclass(frozen=True)
class ReleaseRequest:
    """One release, as the workflow declared it."""

    repository: str
    tag: str
    body: str = ""
    name: str = ""
    target: str = ""
    patterns: tuple[str, ...] = ()
    verify_tag: bool = False
    draft: bool = False
    prerelease: bool = False
    generate_notes: bool = False
    fail_on_unmatched: bool = False


def match_files(
    patterns: Sequence[str], *, fail_on_unmatched: bool, warn: Callable[[str], None]
) -> list[str]:
    """Expand the globs into a de-duplicated list of regular files.

    Checked before the release is touched, so a refusal leaves nothing behind.
    """
    files: dict[str, None] = {}  # a dict is an ordered set
    for pattern in patterns:
        matches = sorted(
            path
            for path in glob.glob(pattern, recursive=True, include_hidden=True)
            if os.path.isfile(path)
        )
        if not matches:
            if fail_on_unmatched:
                raise ReleaseError(f"pattern matches no file: {pattern!r}")
            warn(f"::warning::pattern matches no file: {pattern!r}")
        files.update(dict.fromkeys(matches))
    names: set[str] = set()
    for path in files:
        # `gh` reads "file#label" as a display label, and a leading dash as a
        # flag. Neither occurs in our artifacts, so refuse rather than guess.
        if "#" in path or path.startswith("-"):
            raise ReleaseError(f"unsupported asset path: {path!r}")
        name = os.path.basename(path)
        if name in names:
            raise ReleaseError(f"two files would become the same asset: {name!r}")
        names.add(name)
    return list(files)


def _checked(run_gh: GhRunner, args: Sequence[str], say: Callable[[str], None]) -> str:
    result = run_gh(args)
    if result.returncode != 0:
        raise ReleaseError(f"gh {' '.join(args[:2])} failed: {result.stderr.strip()}")
    # Show warnings, and the release URL that `gh release` prints. `gh api`
    # output is data for us (notes built from commit titles), not for the log.
    shown = [result.stderr]
    if args[0] == "release":
        shown.append(result.stdout)
    for text in shown:
        if text.strip():
            say(text.strip())
    return result.stdout


def find_release(run_gh: GhRunner, repository: str, tag: str) -> dict | None:
    """Return the release (draft or published) for ``tag``, or ``None``.

    Only gh's explicit "release not found" means absent. An expired token or a
    network failure must not look like permission to create a second release.
    """
    result = run_gh(
        [
            "release",
            "view",
            tag,
            "--repo",
            repository,
            "--json",
            "body,isDraft,isImmutable,name,targetCommitish",
        ]
    )
    if result.returncode == 0:
        return json.loads(result.stdout)
    if result.stderr.strip() == "release not found":
        return None
    raise ReleaseError(f"cannot look up release {tag!r}: {result.stderr.strip()}")


def publish(
    request: ReleaseRequest,
    run_gh: GhRunner,
    say: Callable[[str], None] = print,
) -> None:
    """Make the release for ``request.tag`` match the request."""
    tag, repo = request.tag, request.repository
    if not repo or not tag or tag.startswith("-"):
        raise ReleaseError(f"invalid repository or tag: {repo!r} {tag!r}")
    files = match_files(
        request.patterns, fail_on_unmatched=request.fail_on_unmatched, warn=say
    )
    existing = find_release(run_gh, repo, tag)
    if existing and existing.get("isImmutable") and not existing.get("isDraft"):
        raise ReleaseError(
            f"release {tag!r} is already published and immutable, so its files "
            "cannot be replaced. Nothing was changed; publish a new tag instead."
        )
    where = [tag, "--repo", repo]
    verify = ["--verify-tag"] if request.verify_tag else []
    flags = ["--prerelease"] if request.prerelease else []

    with tempfile.TemporaryDirectory() as directory:
        notes_file = Path(directory) / "notes.md"

        if existing is None:
            notes_file.write_text(request.body, encoding="utf-8")
            if request.draft:
                flags.append("--draft")
            if request.generate_notes:
                flags.append("--generate-notes")  # our notes go first
            if request.target:
                flags += ["--target", request.target]
            say(f"Creating release {tag} with {len(files)} file(s)")
            _checked(
                run_gh,
                ["release", "create", *where, *verify, *flags]
                + ["--title", request.name or tag, "--notes-file", str(notes_file)]
                + files,
                say,
            )
            return

        say(f"Updating existing release {tag} with {len(files)} file(s)")
        notes = request.body
        if request.generate_notes:
            # `gh release edit` cannot generate notes, so ask the API.
            api = ["api", "--method", "POST", f"repos/{repo}/releases/generate-notes"]
            api += ["-f", f"tag_name={tag}", "--jq", ".body"]
            if request.target:
                api += ["-f", f"target_commitish={request.target}"]
            generated = _checked(run_gh, api, say).rstrip("\n")
            notes = f"{notes}\n\n{generated}" if notes else generated
        else:
            notes = notes or existing.get("body") or ""
        notes_file.write_text(notes, encoding="utf-8")
        if request.target and request.target != existing.get("targetCommitish"):
            flags += ["--target", request.target]
        title = request.name or existing.get("name") or tag
        _checked(
            run_gh,
            ["release", "edit", *where, *flags]
            + ["--title", title, "--notes-file", str(notes_file)],
            say,
        )
        if files:
            _checked(run_gh, ["release", "upload", *where, "--clobber", *files], say)
        if existing.get("isDraft") and not request.draft:
            _checked(run_gh, ["release", "edit", *where, *verify, "--draft=false"], say)


def request_from(argv: Sequence[str], env: Mapping[str, str]) -> ReleaseRequest:
    """Combine the workflow's flags with its environment."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("patterns", nargs="*", help="globs of files to attach")
    parser.add_argument("--verify-tag", action="store_true")
    parser.add_argument("--draft", action="store_true")
    parser.add_argument("--prerelease", action="store_true")
    parser.add_argument("--generate-notes", action="store_true")
    parser.add_argument("--fail-on-unmatched-files", action="store_true")
    args = parser.parse_args(argv)
    return ReleaseRequest(
        repository=env.get("GITHUB_REPOSITORY", ""),
        tag=env.get("RELEASE_TAG", ""),
        body=env.get("RELEASE_BODY", "").strip(),
        name=env.get("RELEASE_NAME", ""),
        target=env.get("RELEASE_TARGET", ""),
        patterns=tuple(args.patterns),
        verify_tag=args.verify_tag,
        draft=args.draft,
        prerelease=args.prerelease,
        generate_notes=args.generate_notes,
        fail_on_unmatched=args.fail_on_unmatched_files,
    )


def run_real_gh(args: Sequence[str]) -> subprocess.CompletedProcess[str]:
    """The production runner: an argument list, so no shell ever parses it."""
    return subprocess.run(["gh", *args], capture_output=True, text=True, check=False)


def main() -> int:
    try:
        publish(request_from(sys.argv[1:], os.environ), run_real_gh)
    except (ReleaseError, OSError, ValueError) as error:
        print(f"Release publication failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
