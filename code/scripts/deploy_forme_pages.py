#!/usr/bin/env python3
"""Publish a Forme deploy input to ``gh-pages`` without running any Forme code.

Why this file exists
====================

The blog, products and landing sites are built by Forme, a TypeScript program
with an npm dependency tree. ``forme build --deploy-input`` leaves behind a
small, self-describing bundle::

    deploy-input/
      deploy-manifest.json          which files, their sizes and SHA-256
      content/<base64url sha256>.bin    the bytes, stored once per digest

Publishing that bundle used to mean installing Forme again, npm and all, in the
job that holds a token able to write to the repository. A single bad dependency
there could publish anything anywhere. This file does the publishing half with
``git`` and the Python standard library instead, so the build job can stay
read-only and the write job runs nothing that came from npm.

What it keeps from ``forme deploy``
===================================

The branch records which files each site owns, in
``.forme/deployments/<owner>.json``. The rules are Forme's (FM08 and FM-B046):

* a file this owner wrote before and no longer produces is deleted;
* a file that exists but that this owner does not own is never overwritten;
* two owners never share a path;
* the ownership record is written in the same commit as the files, in the same
  byte format, so ``forme deploy --dry-run`` in the build job still reads it.

What it adds
============

The bundle is made by the build, so it is treated as untrusted data. ``--allow``
names, in the reviewed workflow file, the only places this owner may write::

    --allow blog/          everything below blog/
    --allow index.html     exactly that file

A tampered build can change its own site, and nothing else.

An old run never replaces a newer one
=====================================

"Re-run failed jobs" on last week's run would republish last week's files. So
each publish also writes ``.forme/publish-order/<owner>.json``, in the same
commit, naming the workflow file and its ``GITHUB_RUN_NUMBER``. That number
rises with every new run and stays the same on a re-run. A run whose number is
lower than the recorded one publishes nothing and warns (exit 0).

There is one record per site owner. Run numbers are only comparable within one
workflow file, so a run whose workflow differs from the recorded one is refused:
otherwise, after a rename, a re-run of the old file could roll the site back.
The recorded name includes ``owner/repo``, so renaming or transferring the
repository is refused in the same way.

Why this and not "is my commit still the newest on main?": it needs no history
and no second copy of each workflow's path filters, it also orders manual and
scheduled runs, and it is checked against the very commit the push builds on.

To roll a site back on purpose, revert on ``main``: that is a new run.

Recovery: deleting ``.forme/publish-order/<owner>.json`` on ``gh-pages`` resets
the guard, and the next run to publish is accepted. Do that after renaming the
workflow file, or renaming or transferring the repository, or if the record is
damaged or holds a number no run can reach.

Because the record changes with every new run, a new run commits (and triggers a
Pages build) even when the site's files are unchanged. Only a re-run of the last
run publishes nothing, unless the branch was since changed under it, which it
repairs.

The guard lives in the workflow that runs. A re-run of a run created before this
publisher replaced ``forme deploy`` uses the old workflow, without the guard.

What it leaves out
==================

``forme deploy --bootstrap-ownership`` claimed legacy files once, before the
first ownership record existed. All three records exist now, so a missing one
is an error here rather than something to guess about.

The ``gh-pages`` files are never written to disk: the commit is put together in
git's index (``hash-object``, ``update-index``, ``write-tree``), so a symbolic
link on the branch cannot redirect a write.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import stat
import sys
import tempfile
import time
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

# ``python3 -I`` leaves the script's own directory off the import path. Add just
# that directory, which holds reviewed code, to share the git and token handling.
sys.path.append(str(Path(__file__).resolve().parent))

from deploy_gh_pages import (
    ATTEMPTS,
    BRANCH,
    Author,
    DeployError,
    GitRunner,
    authorised,
    git_environment,
    run_git,
)

OWNERSHIP = ".forme/deployments/"
#: Which run last published each site. Forme reads only ``deployments/``.
ORDER = ".forme/publish-order/"
MAX_FILES = 100_000
MAX_FILE_BYTES = 100 * 1024 * 1024
MAX_TOTAL_BYTES = 1024 * 1024 * 1024
MAX_MANIFEST_BYTES = 16 * 1024 * 1024
#: Paths handed to one git command; keeps the command line short.
BATCH = 200

# ``output_path`` mirrors ``validateOutputPath`` in
# code/packages/typescript/forme-deploy-runner-core/src/manifest.ts: change the
# two together. The segment pattern below already excludes what that function
# rejects separately (leading "/", backslashes, drive letters, control
# characters, a trailing space), and is ASCII only, so characters are bytes.
SEGMENT = re.compile(r"[A-Za-z0-9._~!$&'()*+,;=@-]+")
WINDOWS_RESERVED = re.compile(
    r"(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?", re.IGNORECASE
)
PROTOTYPE_SEGMENTS = frozenset({"__proto__", "constructor", "prototype"})
#: Ours on top of Forme's: repository metadata, and the records above.
RESERVED_SEGMENTS = frozenset({".git", ".forme", ".github"})
OWNER = re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")
RUN_NUMBER = re.compile(r"[1-9][0-9]{0,17}")


@dataclass(frozen=True)
class Run:
    """The workflow run that is publishing."""

    workflow: str  # "owner/repo/.github/workflows/name.yml"
    number: int


def log_value(value: object) -> str:
    """``value`` as it may safely appear in a log line or an error message.

    GitHub Actions reads commands out of the log: ``::name::`` at the start of a
    line, and the older ``##[name]``, which may be honoured in the middle of
    one. Text from the branch, the build or another program could hold either.

    ``repr`` puts the value on one line, because it escapes every character that
    ends one (``\\n``, ``\\r``, ``\\x85``, ``\\u2028`` and the rest). It leaves
    ``##[`` alone, so one character of that, and of ``::``, is written as an
    escape too::

        ##[add-mask]  ->  '##\\x5badd-mask]'
        ::error::     ->  ':\\x3aerror:\\x3a'
    """
    return repr(value).replace("##[", "##\\x5b").replace("::", ":\\x3a")


def output_path(text: object) -> str:
    """``text`` if it is a plain relative file path, else ``DeployError``."""
    if not isinstance(text, str) or not text or len(text) > 2048:
        raise DeployError(f"unsafe output path: {log_value(text)}")
    for part in text.split("/"):
        if (
            not SEGMENT.fullmatch(part)
            or part in {".", ".."}
            or part.endswith(".")
            or len(part) > 255
            or WINDOWS_RESERVED.fullmatch(part)
            or part in PROTOTYPE_SEGMENTS
            or part.lower() in RESERVED_SEGMENTS
        ):
            raise DeployError(f"unsafe output path: {log_value(text)}")
    return text


def in_scope(path: str, allowed: Sequence[str]) -> bool:
    """``dir/`` entries allow what is below them; others allow one file."""
    return any(
        path.startswith(entry) if entry.endswith("/") else path == entry
        for entry in allowed
    )


def overlapping(paths: set[str], others: set[str]) -> str | None:
    """A path of ``paths`` that equals, contains or sits inside one of ``others``."""

    def parents(path: str) -> list[str]:
        parts = path.split("/")
        return ["/".join(parts[:end]) for end in range(1, len(parts))]

    folders = {folder for path in others for folder in parents(path)}
    for path in sorted(paths):
        if path in others or path in folders:
            return path
        if any(folder in others for folder in parents(path)):
            return path
    return None


def parse_json(data: bytes, what: str) -> dict:
    """Strict JSON object: UTF-8, and no key written twice."""

    def pairs(items: list[tuple[str, object]]) -> dict:
        result = dict(items)
        if len(result) != len(items):
            raise ValueError("duplicate key")
        return result

    try:
        value = json.loads(data.decode("utf-8"), object_pairs_hook=pairs)
    except (ValueError, RecursionError) as error:
        raise DeployError(f"{log_value(what)} is not valid JSON: {error}") from error
    if not isinstance(value, dict):
        raise DeployError(f"{log_value(what)} is not a JSON object")
    return value


def read_regular(path: Path, limit: int) -> bytes:
    """The bytes of an ordinary file; a link or device is refused."""
    info = os.lstat(path)
    if not stat.S_ISREG(info.st_mode) or info.st_size > limit:
        raise DeployError(f"not a bounded regular file: {log_value(path.name)}")
    return path.read_bytes()


def blob_sha(data: bytes) -> str:
    """The name git gives these bytes."""
    return hashlib.sha1(b"blob %d\x00" % len(data) + data).hexdigest()


def read_input(
    input_dir: Path, allowed: Sequence[str]
) -> dict[str, tuple[str, str, Path]]:
    """Verify the whole bundle: ``path -> (sha256, git blob sha, file)``.

    Every byte that will be published is checked against the manifest before
    the branch is touched.
    """
    content = input_dir / "content"
    if input_dir.is_symlink() or content.is_symlink() or not content.is_dir():
        raise DeployError(f"not a deploy input directory: {log_value(str(input_dir))}")
    manifest = parse_json(
        read_regular(input_dir / "deploy-manifest.json", MAX_MANIFEST_BYTES),
        "deploy-manifest.json",
    )
    files = manifest.get("files")
    if manifest.get("version") != 1 or not isinstance(files, dict):
        raise DeployError("deploy-manifest.json is not a version 1 manifest")
    if not 0 < len(files) <= MAX_FILES or manifest.get("fileCount") != len(files):
        raise DeployError("deploy-manifest.json has a wrong file count")

    result: dict[str, tuple[str, str, Path]] = {}
    checked: dict[str, tuple[int, str]] = {}  # digest -> (size, blob sha)
    total = 0
    for name in sorted(files):
        path = output_path(name)
        entry = files[name]
        if not isinstance(entry, dict) or entry.get("outputPath") != path:
            raise DeployError(f"manifest entry does not match its key: {log_value(path)}")
        if not in_scope(path, allowed):
            raise DeployError(f"outside this site's allowed paths: {log_value(path)}")
        digest = entry.get("sha256")
        try:
            raw = base64.b64decode(str(digest), validate=True)
        except ValueError as error:
            raise DeployError(f"bad SHA-256 for {log_value(path)}") from error
        if len(raw) != 32 or base64.b64encode(raw).decode() != digest:
            raise DeployError(f"bad SHA-256 for {log_value(path)}")
        store = content / (base64.urlsafe_b64encode(raw).decode().rstrip("=") + ".bin")
        if digest not in checked:
            data = read_regular(store, MAX_FILE_BYTES)
            if hashlib.sha256(data).digest() != raw:
                raise DeployError(f"content does not match its SHA-256: {log_value(path)}")
            checked[digest] = (len(data), blob_sha(data))
        size, sha = checked[digest]
        if entry.get("sizeBytes") != size:
            raise DeployError(f"content has the wrong size: {log_value(path)}")
        total += size
        result[path] = (digest, sha, store)
    if total != manifest.get("totalSizeBytes") or total > MAX_TOTAL_BYTES:
        raise DeployError("deploy-manifest.json has a wrong total size")
    if overlapping_self := self_overlap(set(result)):
        raise DeployError(
            f"a file is also used as a directory: {log_value(overlapping_self)}"
        )
    return result


def self_overlap(paths: set[str]) -> str | None:
    """A path that needs another listed *file* to be a directory."""
    for path in sorted(paths):
        parts = path.split("/")
        if any("/".join(parts[:end]) in paths for end in range(1, len(parts))):
            return path
    return None


def serialise_ownership(owner: str, files: Mapping[str, tuple[str, str]]) -> bytes:
    """The bytes Forme's ``serializeOwnership`` writes."""
    record = {
        "version": 1,
        "owner": owner,
        "destination": "",
        "files": {
            path: {"sha256": files[path][0], "gitBlobSha": files[path][1]}
            for path in sorted(files)
        },
    }
    return (json.dumps(record, separators=(",", ":")) + "\n").encode("ascii")


def serialise_order(owner: str, run: Run) -> bytes:
    """The bytes of a publish-order record."""
    record = {
        "version": 1,
        "owner": owner,
        "workflow": run.workflow,
        "runNumber": run.number,
    }
    return (json.dumps(record, separators=(",", ":")) + "\n").encode("ascii")


def newer_run(data: bytes, owner: str, run: Run) -> int | None:
    """The recorded run number if it is above this run's, else ``None``.

    A record written by another workflow file raises ``DeployError``.
    """
    record = parse_json(data, f"{ORDER}{owner}.json")
    number = record.get("runNumber")
    if (
        record.get("version") != 1
        or record.get("owner") != owner
        or not isinstance(record.get("workflow"), str)
        or type(number) is not int
        or number < 1
    ):
        raise DeployError(f"unusable publish-order record: {ORDER}{owner}.json")
    if record["workflow"] != run.workflow:
        raise DeployError(
            "publish-order record belongs to workflow "
            f"{log_value(record['workflow'])}; if the workflow file or the "
            f"repository was renamed or moved, delete {ORDER}{owner}.json "
            f"on {BRANCH} to reset"
        )
    return number if number > run.number else None


def plan(
    entries: Mapping[str, tuple[str, str]],
    owners: Mapping[str, dict],
    owner: str,
    desired: Mapping[str, tuple[str, str, Path]],
    allowed: Sequence[str],
) -> list[str]:
    """Check the new files against the branch; return the paths to delete.

    ``entries`` is the branch tip (``path -> (mode, sha)``) and ``owners`` the
    ownership records on it.
    """
    mine = owners.get(owner)
    if mine is None:
        raise DeployError(f"no ownership record for {log_value(owner)} on {BRANCH}")
    previous = set(mine["files"])
    others = {
        path
        for name, record in owners.items()
        if name != owner
        for path in record["files"]
    }
    if clash := overlapping(set(desired) | previous, others):
        raise DeployError(f"another site owns this path: {log_value(clash)}")
    for path in desired:
        parts = path.split("/")
        if any("/".join(parts[:end]) in entries for end in range(1, len(parts))):
            raise DeployError(f"a file on {BRANCH} is in the way of: {log_value(path)}")
        if path in entries:
            if path not in previous:
                raise DeployError(
                    f"would overwrite a file we do not own: {log_value(path)}"
                )
            if entries[path][0] != "100644":
                raise DeployError(f"not a regular file on {BRANCH}: {log_value(path)}")
        elif any(other.startswith(path + "/") for other in entries):
            raise DeployError(f"would replace a directory: {log_value(path)}")
    stale = sorted(previous - set(desired))
    for path in stale:
        if not in_scope(output_path(path), allowed):
            raise DeployError(f"owned file outside the allowed paths: {log_value(path)}")
    return [path for path in stale if path in entries]


def deploy(
    *,
    input_dir: Path,
    owner: str,
    allowed: Sequence[str],
    remote: str,
    author: Author,
    run: Run,
    environment: Mapping[str, str],
    token: str | None,
    work_root: Path,
    git: GitRunner = run_git,
    sleep: Callable[[float], None] = time.sleep,
    log: Callable[[str], None] = print,
) -> bool:
    """Publish; return ``False`` when the branch already had exactly this."""
    if not OWNER.fullmatch(owner):
        raise DeployError(f"unsafe deployment owner: {log_value(owner)}")
    if not allowed:
        raise DeployError("at least one --allow entry is required")
    for entry in allowed:
        output_path(entry.removesuffix("/"))
    desired = read_input(input_dir, allowed)

    quiet = git_environment(environment)
    networked = authorised(quiet, remote, token)
    checkout = work_root / BRANCH
    record_path = f"{OWNERSHIP}{owner}.json"
    order_path = f"{ORDER}{owner}.json"

    def invoke(arguments, cwd, env):
        """Run git; output that is not UTF-8 is an error, not a traceback."""
        try:
            return git(arguments, cwd, env)
        except UnicodeError as error:
            raise DeployError(
                f"git {arguments[0]} printed output that is not UTF-8"
            ) from error

    def call(*arguments: str, cwd: Path = checkout, online: bool = False) -> str:
        result = invoke(arguments, cwd, networked if online else quiet)
        if result.returncode != 0:
            # stderr can quote the server and file names on the branch.
            raise DeployError(
                f"git {arguments[0]} failed: {log_value(result.stderr.strip())}"
            )
        return result.stdout

    def tree(commit: str) -> dict[str, tuple[str, str]]:
        listing = call("ls-tree", "-r", "-z", "--full-tree", commit)
        entries = {}
        for item in filter(None, listing.split("\x00")):
            details, path = item.split("\t", 1)
            mode, _, sha = details.split(" ")
            entries[path] = (mode, sha)
        return entries

    def ownership(entries: Mapping[str, tuple[str, str]]) -> dict[str, dict]:
        records = {}
        for path, (mode, sha) in entries.items():
            if not path.startswith(OWNERSHIP):
                continue
            name = path.removeprefix(OWNERSHIP).removesuffix(".json")
            if mode != "100644" or path != f"{OWNERSHIP}{name}.json":
                raise DeployError(f"unexpected ownership entry: {log_value(path)}")
            record = parse_json(call("cat-file", "blob", sha).encode(), path)
            if (
                record.get("version") != 1
                or record.get("owner") != name
                or record.get("destination") != ""
                or not isinstance(record.get("files"), dict)
            ):
                raise DeployError(f"unusable ownership record: {log_value(path)}")
            records[name] = record
        return records

    def superseded(entries: Mapping[str, tuple[str, str]]) -> bool:
        """True, with a warning, if a newer run has already published."""
        if order_path not in entries:
            return False
        mode, sha = entries[order_path]
        if mode != "100644":
            raise DeployError(f"unexpected publish-order entry: {order_path}")
        number = newer_run(call("cat-file", "blob", sha).encode(), owner, run)
        if number is None:
            return False
        log(
            f"::warning::{owner}: not publishing. Run {number} of this workflow "
            f"already published, and this is the older run {run.number}. "
            "Start a new run to deploy again."
        )
        return True

    def store(files: Mapping[Path, str]) -> None:
        """Write blobs, and check git named them as we expected."""
        items = list(files.items())
        for start in range(0, len(items), BATCH):
            batch = items[start : start + BATCH]
            written = call(
                "hash-object", "-w", "--no-filters", "--",
                *(str(path) for path, _ in batch),
            ).split()
            if written != [sha for _, sha in batch]:
                raise DeployError("a content file changed while it was published")

    call(
        "clone", "--quiet", "--depth=1", "--single-branch", "--no-tags",
        "--no-checkout", "--branch", BRANCH, "--", remote, str(checkout),
        cwd=work_root, online=True,
    )  # fmt: skip
    store({file: sha for _, sha, file in desired.values()})
    record = serialise_ownership(
        owner, {path: (digest, sha) for path, (digest, sha, _) in desired.items()}
    )
    record_file = work_root / "ownership.json"
    record_file.write_bytes(record)
    record_sha = blob_sha(record)
    order_file = work_root / "publish-order.json"
    order = serialise_order(owner, run)
    order_file.write_bytes(order)
    order_sha = blob_sha(order)
    store({record_file: record_sha, order_file: order_sha})

    base = call("rev-parse", "HEAD").strip()
    ours = ""  # empty until our commit sits on ``base``
    for attempt in range(1, ATTEMPTS + 1):
        if not ours:
            entries = tree(base)
            if superseded(entries):
                return False
            stale = plan(entries, ownership(entries), owner, desired, allowed)
            call("read-tree", base)
            for start in range(0, len(stale), BATCH):
                batch = stale[start : start + BATCH]
                call("update-index", "--force-remove", "--", *batch)
            added = [(path, sha) for path, (_, sha, _) in desired.items()]
            added += [(record_path, record_sha), (order_path, order_sha)]
            for start in range(0, len(added), BATCH):
                call(
                    "update-index", "--add",
                    *(
                        argument
                        for path, sha in added[start : start + BATCH]
                        for argument in ("--cacheinfo", f"100644,{sha},{path}")
                    ),
                )  # fmt: skip
            written_tree = call("write-tree").strip()
            if written_tree == call("rev-parse", f"{base}^{{tree}}").strip():
                log(f"{owner}: already up to date, nothing to publish")
                return False
            ours = call(
                "-c", f"user.name={author.name}",
                "-c", f"user.email={author.email}",
                "-c", "commit.gpgsign=false",
                "commit-tree", written_tree, "-p", base,
                "-m", f"forme deploy: {owner}",
            ).strip()  # fmt: skip
        push = invoke(
            ("push", "--quiet", "origin", f"{ours}:refs/heads/{BRANCH}"),
            checkout,
            networked,
        )
        if push.returncode == 0:
            log(f"{owner}: published to {BRANCH} as {ours}")
            return True

        # Refused or broken off. Ask the server where the branch is now; if
        # even that fails, push the same commit again. A new commit would be
        # refused if this one had in fact landed.
        fetch = invoke(
            ("fetch", "--quiet", "--depth=1", "--no-tags", "origin", BRANCH),
            checkout,
            networked,
        )
        tip = (
            call("rev-parse", "FETCH_HEAD").strip() if fetch.returncode == 0 else ""
        )
        if tip == ours:  # the push landed although git reported an error
            log(f"{owner}: published to {BRANCH} as {ours}")
            return True
        if tip and tip != base:
            moved = tree(tip)
            # Everything we write is there: our push landed and another writer
            # has since added to the branch. Our two records alone would not
            # show that, because ``base`` may already have held both while a
            # file of ours had been changed by hand.
            if all(moved.get(path) == ("100644", sha) for path, sha in added):
                log(f"{owner}: published to {BRANCH}")
                return True
            if superseded(moved):
                return False
            # Another site may move the branch; a deploy of *this* site that
            # carries no run number must not be overwritten. Our own record
            # means only files changed since, and building again restores them.
            ours_or_base = (entries.get(record_path), ("100644", record_sha))
            if moved.get(record_path) not in ours_or_base:
                raise DeployError(f"another deploy of {owner} got there first")
            base, ours = tip, ""
        if attempt < ATTEMPTS:
            log(f"push failed; retrying (attempt {attempt} of {ATTEMPTS})")
            sleep(2**attempt)
    raise DeployError(
        "gave up after "
        f"{ATTEMPTS} failed pushes: {log_value(push.stderr.strip())}"
    )


def main(
    argv: Sequence[str] | None = None,
    environment: Mapping[str, str] | None = None,
) -> int:
    environment = os.environ if environment is None else environment
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--input-dir", type=Path, required=True)
    parser.add_argument("--owner", required=True, help="ownership record name")
    parser.add_argument(
        "--allow", action="append", required=True, help="dir/ or file, repeatable"
    )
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
        number = environment["GITHUB_RUN_NUMBER"]
        if not RUN_NUMBER.fullmatch(number):
            raise DeployError(
                "GITHUB_RUN_NUMBER is not a run number: " + log_value(number)
            )
        workflow = environment["GITHUB_WORKFLOW_REF"].partition("@")[0]
        with tempfile.TemporaryDirectory(prefix="forme-pages-") as work:
            deploy(
                input_dir=args.input_dir.absolute(),
                owner=args.owner,
                allowed=args.allow,
                remote=remote,
                author=Author(actor, f"{actor}@users.noreply.github.com"),
                run=Run(workflow, int(number)),
                environment=environment,
                token=token,
                work_root=Path(work),
            )
    except KeyError as error:
        print(f"Pages deploy failed: {error} is not set", file=sys.stderr)
        return 1
    except DeployError as error:
        # Every untrusted part was escaped where the message was made.
        print(f"Pages deploy failed: {error}", file=sys.stderr)
        return 1
    except OSError as error:
        # Its text holds a file name, which ``repr`` alone would not make safe.
        print(f"Pages deploy failed: {log_value(str(error))}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
