"""Deterministic repository statistics for the portfolio site (PF-003).

Why this file exists
====================

The portfolio pages quote numbers: how many packages, specs, BUILD files,
lessons.  A number typed by hand goes stale the day after it is written, and a
careful reader who re-counts will find the gap.  So every number on the site
comes from *this* script, which counts them from git, writes them to
``code/sites/data/portfolio-stats.json``, and fails CI when the committed file
no longer matches what git says.  The claims lint (PF-002) then refuses any
``{{stat:key}}`` token that is not a key of that JSON file.

Design rules
============

1. **Count from git, never from the filesystem.**  Contributors and CI use
   sparse checkouts (``git sparse-checkout``) in which most of ``code/`` is
   simply not on disk.  A walk of the working tree would report a tiny repo and
   differ from machine to machine.  ``git ls-tree -r --name-only <rev>`` lists
   every tracked path at a commit regardless of what is checked out, so the
   same revision always yields the same numbers.

2. **A statistics file cannot contain its own commit.**  The JSON records the
   commit it was *computed at*.  ``--check`` re-computes at that recorded
   commit and compares byte for byte.  The check therefore proves "this file is
   exactly what the script produces for that commit" (nobody hand-edited it),
   and refreshing is a deliberate act: ``--out`` at a newer ``--rev``.

3. **Deterministic output.**  Sorted keys, two-space indent, trailing newline,
   dates derived from commit timestamps (never "now").

4. **Stdlib only, works under ``python3 -I``.**  Git is invoked with an argv
   list (no shell), so a revision string can never become a shell command; a
   revision that starts with ``-`` is refused so it cannot become a git option.

The CI time series
==================

``code/sites/data/ci-time-series.json`` is a *measured snapshot*, not something
derivable from git: it records how long pull-request CI took to finish (queueing
included) at several dates, as p50/p90 minutes over ``n`` runs.  It is seeded
with committed values and can be extended with ``--refresh-ci``, which calls
``gh api``.  ``--refresh-ci`` needs network and credentials, so it is never run
in CI; the committed JSON is what the site reads.

Usage::

    python3 -I code/scripts/portfolio_stats.py --out code/sites/data/portfolio-stats.json
    python3 -I code/scripts/portfolio_stats.py --check
    python3 -I code/scripts/portfolio_stats.py --refresh-ci [--date 2026-12-15]
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import subprocess
import sys
from collections.abc import Callable, Iterable
from pathlib import Path, PurePosixPath

import tomllib

SCHEMA_VERSION = 1
STATS_REL = "code/sites/data/portfolio-stats.json"
CI_REL = "code/sites/data/ci-time-series.json"

#: First month of the growth series: the repository's first commits are March 2026.
SERIES_START = (2026, 3)

#: Lessons moved from one ``lessons.md`` of bullets to one-file-per-lesson shards
#: in ``lessons.d/``.  Before the shards existed there is no countable unit.
LESSONS_SHARD_DIR = "lessons.d/"

REPO_ROOT = Path(__file__).resolve().parents[2]

_REV_RE = re.compile(r"^[0-9A-Za-z][0-9A-Za-z._/~^@{}+-]*$")
_SHA_RE = re.compile(r"^[0-9a-f]{40}$")


class StatsError(Exception):
    """A user-facing failure: bad revision, missing history, drifted file."""


# --------------------------------------------------------------------------
# git access
# --------------------------------------------------------------------------

GitRunner = Callable[[list[str]], bytes]


def make_git(repo: Path) -> GitRunner:
    """Return a function that runs ``git -C repo <args>`` and returns stdout.

    argv list, no shell: there is nothing to inject into.
    """

    def run(args: list[str]) -> bytes:
        proc = subprocess.run(
            ["git", "-C", str(repo), *args],
            capture_output=True,
            check=False,
        )
        if proc.returncode != 0:
            raise StatsError(
                f"git {' '.join(args[:3])} failed: {proc.stderr.decode('utf-8', 'replace').strip()}"
            )
        return proc.stdout

    return run


def check_rev(rev: str) -> str:
    """Refuse anything that could be read by git as an option or is odd-shaped."""
    if not _REV_RE.match(rev):
        raise StatsError(f"refusing suspicious revision {rev!r}")
    return rev


def resolve(git: GitRunner, rev: str) -> str:
    """Resolve ``rev`` to a full 40-hex commit SHA."""
    sha = git(["rev-parse", "--verify", "--end-of-options", check_rev(rev) + "^{commit}"]).decode().strip()
    if not _SHA_RE.match(sha):
        raise StatsError(f"revision {rev!r} did not resolve to a commit")
    return sha


def list_paths(git: GitRunner, sha: str) -> list[str]:
    """Every tracked path at ``sha`` (``git ls-tree -r --name-only``).

    ``-z`` keeps odd file names (spaces, newlines) intact.
    """
    out = git(["ls-tree", "-r", "-z", "--name-only", sha])
    return [p.decode("utf-8", "surrogateescape") for p in out.split(b"\0") if p]


def commit_epoch(git: GitRunner, sha: str) -> int:
    return int(git(["show", "-s", "--format=%ct", sha]).decode().strip())


def utc_date(epoch: int) -> str:
    return dt.datetime.fromtimestamp(epoch, dt.timezone.utc).strftime("%Y-%m-%d")


# --------------------------------------------------------------------------
# counting from a path list (pure functions: easy to test with literals)
# --------------------------------------------------------------------------


def _unit_dirs(paths: Iterable[str], root: str) -> set[tuple[str, str]]:
    """The ``(lane, name)`` pairs of ``root/<lane>/<name>/...`` paths.

    A *package* in this repository is a directory two levels under
    ``code/packages``: the first level is the language lane, the second the
    package.  Files directly inside a lane directory do not count.
    """
    prefix = root.rstrip("/") + "/"
    found: set[tuple[str, str]] = set()
    for p in paths:
        if not p.startswith(prefix):
            continue
        parts = PurePosixPath(p[len(prefix):]).parts
        if len(parts) >= 3:  # lane / name / at-least-a-file
            found.add((parts[0], parts[1]))
    return found


def count_paths(paths: list[str]) -> dict[str, int]:
    """Counts that need only the list of tracked paths."""
    packages = _unit_dirs(paths, "code/packages")
    programs = _unit_dirs(paths, "code/programs")
    build_files = sum(1 for p in paths if PurePosixPath(p).name == "BUILD")
    specs = sum(
        1
        for p in paths
        if p.startswith("code/specs/") and p.count("/") == 2 and p.endswith(".md")
    )
    families = {
        p.split("/")[2]
        for p in paths
        if p.startswith("code/grammars/") and p.count("/") >= 3
    }
    grammar_files = sum(
        1 for p in paths if p.startswith("code/grammars/") and p.endswith(".grammar")
    )
    token_files = sum(
        1 for p in paths if p.startswith("code/grammars/") and p.endswith(".tokens")
    )
    lessons = sum(
        1
        for p in paths
        if p.startswith(LESSONS_SHARD_DIR)
        and p.count("/") == 1
        and p.endswith(".md")
        and p != LESSONS_SHARD_DIR + "_meta.md"
    )
    capabilities = sum(
        1 for p in paths if PurePosixPath(p).name == "required_capabilities.json"
    )
    return {
        "buildFiles": build_files,
        "grammarFamilies": len(families),
        "grammarFiles": grammar_files,
        "languageLanes": len({lane for lane, _ in packages}),
        "lessonShards": lessons,
        "packages": len(packages),
        "programs": len(programs),
        "requiredCapabilitiesFiles": capabilities,
        "specs": specs,
        "tokenFiles": token_files,
    }


def language_lanes(paths: list[str]) -> list[str]:
    """Names of the language lanes under ``code/packages`` (sorted)."""
    return sorted({lane for lane, _ in _unit_dirs(paths, "code/packages")})


#: Host programming languages: the languages the repository's packages are
#: written *in* and published *for*.  This is the "18 languages" of the
#: portfolio copy.  It is an explicit allowlist, not "every directory", so a new
#: directory under code/packages can never change the headline number silently.
HOST_LANGUAGES = (
    "c", "cpp", "csharp", "dart", "elixir", "fsharp", "go", "haskell", "java",
    "kotlin", "lua", "ocaml", "perl", "python", "ruby", "rust", "swift", "typescript",
)

#: Directories under code/packages that are NOT host languages.  They hold the
#: repository's own languages and toolchains (mosaic: the UI language; starlark
#: and twig: languages the repo implements; wasm: an embedded target/runtime),
#: not a lane in which packages are written and tested as a host language.
PROJECT_LANGUAGE_DIRS = ("mosaic", "starlark", "twig", "wasm")


def classify_lanes(paths: list[str]) -> dict[str, object]:
    """Split code/packages directories into host languages and project dirs.

    Fails closed: a directory in neither list raises ``StatsError`` so someone
    must decide which it is (and update the constants above) instead of the
    count drifting.
    """
    lanes = set(language_lanes(paths))
    unknown = sorted(lanes - set(HOST_LANGUAGES) - set(PROJECT_LANGUAGE_DIRS))
    if unknown:
        raise StatsError(
            f"unclassified directories under code/packages: {unknown}; add each to "
            "HOST_LANGUAGES or PROJECT_LANGUAGE_DIRS in portfolio_stats.py"
        )
    host = sorted(lanes & set(HOST_LANGUAGES))
    return {
        "hostLanguageLanes": {"count": len(host), "lanes": host},
        "projectLanguageDirs": sorted(lanes & set(PROJECT_LANGUAGE_DIRS)),
    }


def packages_per_lane(paths: list[str]) -> dict[str, int]:
    counts: dict[str, int] = {}
    for lane, _ in _unit_dirs(paths, "code/packages"):
        counts[lane] = counts.get(lane, 0) + 1
    return dict(sorted(counts.items()))


# --------------------------------------------------------------------------
# Rust dependency ladder
# --------------------------------------------------------------------------

_DEP_TABLES = ("dependencies", "build-dependencies", "dev-dependencies")


def _dep_tables(manifest: dict) -> Iterable[tuple[str, dict]]:
    """Yield ``(kind, table)`` for every dependency table, including ``[target.*]``."""
    for kind in _DEP_TABLES:
        if isinstance(manifest.get(kind), dict):
            yield kind, manifest[kind]
    for tgt in (manifest.get("target") or {}).values():
        if isinstance(tgt, dict):
            for kind in _DEP_TABLES:
                if isinstance(tgt.get(kind), dict):
                    yield kind, tgt[kind]


def registry_deps(manifest: dict, workspace_deps: dict | None = None) -> dict[str, list[str]]:
    """Names of non-path dependencies, grouped as ``{"normal": [...], "dev": [...]}``.

    A dependency is *path-only* when its spec is a table with a ``path`` key
    (a ``version`` next to it is only for publishing; the build uses the path).
    Everything else - a bare version string, a table with ``version``/``git``/
    ``registry`` and no ``path`` - comes from outside the repository.  A
    ``workspace = true`` dependency is looked up in the workspace table; if that
    cannot be resolved it is counted as external, the conservative answer.
    """
    out: dict[str, list[str]] = {"normal": [], "dev": []}
    for kind, table in _dep_tables(manifest):
        bucket = "dev" if kind == "dev-dependencies" else "normal"
        for name, spec in table.items():
            if isinstance(spec, dict) and spec.get("workspace") is True:
                spec = (workspace_deps or {}).get(name)
            if isinstance(spec, dict) and "path" in spec:
                continue
            out[bucket].append(name)
    return {bucket: sorted(set(names)) for bucket, names in out.items()}


def rust_ladder(
    paths: list[str], read_blob: Callable[[str], bytes | None]
) -> dict[str, object]:
    """Classify every Rust crate manifest by whether it needs outside crates.

    ``read_blob(path)`` returns the manifest bytes at the commit being measured.
    Crates are ``code/{packages,programs}/rust/<name>/Cargo.toml``.
    """
    manifests = sorted(
        p
        for p in paths
        if re.fullmatch(r"code/(?:packages|programs)/rust/[^/]+/Cargo\.toml", p)
    )
    workspace_deps: dict = {}
    root = read_blob("code/packages/rust/Cargo.toml")
    if root:
        try:
            workspace_deps = tomllib.loads(root.decode("utf-8")).get("workspace", {}).get(
                "dependencies", {}
            )
        except (tomllib.TOMLDecodeError, UnicodeDecodeError):
            workspace_deps = {}
    no_registry = no_registry_runtime = unparsable = 0
    for m in manifests:
        blob = read_blob(m)
        try:
            manifest = tomllib.loads((blob or b"").decode("utf-8"))
        except (tomllib.TOMLDecodeError, UnicodeDecodeError):
            unparsable += 1
            continue
        deps = registry_deps(manifest, workspace_deps)
        if not deps["normal"]:
            no_registry_runtime += 1
            if not deps["dev"]:
                no_registry += 1
    parsed = len(manifests) - unparsable
    return {
        "crates": len(manifests),
        "unparsableManifests": unparsable,
        "withoutRegistryDepsAnyKind": no_registry,
        "withoutRegistryRuntimeDeps": no_registry_runtime,
        "withRegistryRuntimeDeps": parsed - no_registry_runtime,
    }


def batch_blob_reader(repo: Path, sha: str, wanted: list[str]) -> Callable[[str], bytes | None]:
    """Read many blobs with ONE ``git cat-file --batch`` process.

    Thousands of ``git show`` processes are slow; in a blobless clone each also
    triggers a network fetch.  ``--batch`` streams them through a single
    process, and git batches the missing-object fetch for us.
    """
    request = "".join(f"{sha}:{p}\n" for p in wanted).encode()
    proc = subprocess.run(
        ["git", "-C", str(repo), "cat-file", "--batch"],
        input=request,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        raise StatsError("git cat-file --batch failed: " + proc.stderr.decode("utf-8", "replace"))
    data, pos, blobs = proc.stdout, 0, {}
    for p in wanted:
        nl = data.index(b"\n", pos)
        header = data[pos:nl].split()
        if len(header) == 3 and header[1] == b"blob":
            size = int(header[2])
            blobs[p] = data[nl + 1 : nl + 1 + size]
            pos = nl + 1 + size + 1
        else:  # "<name> missing"
            blobs[p] = None
            pos = nl + 1
    return blobs.get


# --------------------------------------------------------------------------
# growth series
# --------------------------------------------------------------------------


def month_ends(first: tuple[int, int], last_exclusive: tuple[int, int]) -> list[tuple[str, str]]:
    """``[(label, cutoff)]`` for each month from ``first`` up to (excluding) ``last_exclusive``.

    ``label`` is ``YYYY-MM``; ``cutoff`` is the UTC instant that month ends,
    i.e. the first instant of the next month.
    """
    out = []
    y, m = first
    while (y, m) < last_exclusive:
        ny, nm = (y + 1, 1) if m == 12 else (y, m + 1)
        out.append((f"{y:04d}-{m:02d}", f"{ny:04d}-{nm:02d}-01T00:00:00+0000"))
        y, m = ny, nm
    return out


def growth_series(git: GitRunner, repo_sha: str, head_epoch: int) -> list[dict]:
    """BUILD files, specs, packages and lesson shards at each month's last commit.

    Months before the first commit are skipped.  The current (unfinished) month
    is not included: the headline numbers already describe it.
    """
    head = dt.datetime.fromtimestamp(head_epoch, dt.timezone.utc)
    series = []
    for label, cutoff in month_ends(SERIES_START, (head.year, head.month)):
        out = git(
            ["rev-list", "-1", "--first-parent", f"--before={cutoff}", repo_sha]
        ).decode().strip()
        if not out:
            continue
        counts = count_paths(list_paths(git, out))
        has_shards = counts["lessonShards"] > 0
        series.append(
            {
                "month": label,
                "commit": out,
                "buildFiles": counts["buildFiles"],
                "packages": counts["packages"],
                "specs": counts["specs"],
                # Before lessons.d/ existed there was one bullet file, with no
                # countable unit; null means "not measured", not zero.
                "lessonShards": counts["lessonShards"] if has_shards else None,
            }
        )
    return series


# --------------------------------------------------------------------------
# assembling the document
# --------------------------------------------------------------------------


def compute(repo: Path, rev: str, git: GitRunner | None = None) -> dict:
    git = git or make_git(repo)
    sha = resolve(git, rev)
    epoch = commit_epoch(git, sha)
    paths = list_paths(git, sha)
    counts = count_paths(paths)
    manifests = [
        p
        for p in paths
        if re.fullmatch(r"code/(?:packages|programs)/rust/[^/]+/Cargo\.toml", p)
        or p == "code/packages/rust/Cargo.toml"
    ]
    reader = batch_blob_reader(repo, sha, manifests)
    commits = int(git(["rev-list", "--count", sha]).decode().strip())
    return {
        "schemaVersion": SCHEMA_VERSION,
        "commit": sha,
        "commitDate": utc_date(epoch),
        "commitsOnMain": commits,
        "counts": counts,
        "languageLanes": language_lanes(paths),
        **classify_lanes(paths),
        "packagesPerLane": packages_per_lane(paths),
        "rustDependencyLadder": rust_ladder(paths, reader),
        "growth": growth_series(git, sha, epoch),
        "method": (
            "Counted from `git ls-tree -r` at `commit`, never from the working tree. "
            "packages/programs are code/<kind>/<lane>/<name> directories; buildFiles are "
            "files named BUILD; specs are code/specs/*.md; grammarFamilies are directories "
            "under code/grammars; lessonShards are lessons.d/*.md except _meta.md; the Rust "
            "ladder parses each crate's Cargo.toml (a dependency with a `path` is in-repo). "
            "growth rows use the last first-parent commit of each month (UTC)."
        ),
    }


def render(doc: dict) -> str:
    return json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n"


def check_file(repo: Path, stats_path: Path) -> str | None:
    """Return None when the committed file is what the script makes, else a message."""
    try:
        committed = stats_path.read_text(encoding="utf-8")
        recorded = json.loads(committed)["commit"]
    except (OSError, ValueError, KeyError) as exc:
        return f"cannot read {stats_path}: {exc}"
    if not isinstance(recorded, str) or not _SHA_RE.match(recorded):
        return f"{stats_path} has no valid 'commit'"
    try:
        fresh = render(compute(repo, recorded))
    except StatsError as exc:
        return (
            f"cannot recompute at recorded commit {recorded[:12]}: {exc} "
            "(a shallow clone? use fetch-depth: 0)"
        )
    if fresh != committed:
        return (
            f"{stats_path} differs from a fresh computation at {recorded[:12]}; "
            "regenerate with --out (do not hand-edit)"
        )
    return None


# --------------------------------------------------------------------------
# CI time series (measured snapshot; refresh needs `gh`, never run in CI)
# --------------------------------------------------------------------------

CI_METHOD = (
    "Pull-request runs of .github/workflows/ci.yml that succeeded on their first "
    "attempt (run_attempt == 1, conclusion success). Minutes are updated_at minus "
    "created_at, so they include queueing. p50/p90 use nearest-rank percentiles; "
    "n is the number of runs. Seeded rows were measured 2026-11-30 at the listed "
    "dates; their sampling window was not recorded. Rows added by --refresh-ci "
    "sample the 7 days ending on the date, capped at 500 runs."
)

CI_SEED = [
    ("2026-05-15", 5, 7, 54),
    ("2026-06-15", 5, 7, 38),
    ("2026-07-15", 9, 11, 20),
    ("2026-08-15", 11, 17, 81),
    ("2026-09-15", 21, 49, 85),
    ("2026-10-15", 53, 111, 55),
    ("2026-11-25", 120, 184, 34),
]


def seed_ci() -> dict:
    return {
        "schemaVersion": SCHEMA_VERSION,
        "method": CI_METHOD,
        "series": [
            {"date": d, "p50Minutes": a, "p90Minutes": b, "n": n, "source": "seed-2026-11-30"}
            for d, a, b, n in CI_SEED
        ],
    }


def percentile(values: list[float], pct: float) -> float:
    """Nearest-rank percentile of a non-empty list."""
    ordered = sorted(values)
    rank = max(1, -(-int(pct * len(ordered)) // 100))  # ceil(pct*n/100)
    return ordered[min(rank, len(ordered)) - 1]


def _parse_ts(s: str) -> dt.datetime:
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00"))


def ci_row(date: str, runs: list[dict]) -> dict:
    """Build one series row from GitHub workflow-run objects."""
    minutes = [
        (_parse_ts(r["updated_at"]) - _parse_ts(r["created_at"])).total_seconds() / 60
        for r in runs
        if r.get("run_attempt") == 1 and r.get("conclusion") == "success"
    ]
    if not minutes:
        raise StatsError(f"no first-attempt successful runs found for {date}")
    return {
        "date": date,
        "p50Minutes": round(percentile(minutes, 50)),
        "p90Minutes": round(percentile(minutes, 90)),
        "n": len(minutes),
        "source": "gh-api",
    }


def fetch_runs(date: str, gh: Callable[[list[str]], bytes]) -> list[dict]:
    """Pull-request ci.yml runs created in the 7 days ending on ``date``."""
    end = dt.date.fromisoformat(date)
    start = end - dt.timedelta(days=7)
    runs: list[dict] = []
    for page in range(1, 6):
        raw = gh(
            [
                "api", "-X", "GET", "repos/{owner}/{repo}/actions/workflows/ci.yml/runs",
                "-f", "event=pull_request", "-f", "status=success",
                "-f", f"created={start.isoformat()}..{end.isoformat()}",
                "-f", "per_page=100", "-f", f"page={page}",
            ]
        )
        batch = json.loads(raw).get("workflow_runs", [])
        runs.extend(batch)
        if len(batch) < 100:
            break
    return runs[:500]


def refresh_ci(path: Path, date: str, gh: Callable[[list[str]], bytes]) -> dict:
    doc = json.loads(path.read_text(encoding="utf-8")) if path.exists() else seed_ci()
    row = ci_row(date, fetch_runs(date, gh))
    doc["series"] = sorted(
        [r for r in doc["series"] if r["date"] != date] + [row], key=lambda r: r["date"]
    )
    return doc


def run_gh(args: list[str]) -> bytes:  # pragma: no cover - needs network and credentials
    proc = subprocess.run(["gh", *args], capture_output=True, check=False)
    if proc.returncode != 0:
        raise StatsError("gh failed: " + proc.stderr.decode("utf-8", "replace").strip())
    return proc.stdout


# --------------------------------------------------------------------------
# command line
# --------------------------------------------------------------------------


def main(argv: list[str] | None = None, repo: Path = REPO_ROOT, gh=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--rev", default="HEAD", help="commit to measure (default HEAD)")
    ap.add_argument("--out", help="write the stats JSON here (relative to repo root)")
    ap.add_argument("--check", action="store_true", help="fail if the committed stats differ")
    ap.add_argument("--refresh-ci", action="store_true", help="add a CI row via gh (never in CI)")
    ap.add_argument("--date", help="date for --refresh-ci (default: today, UTC)")
    ap.add_argument("--seed-ci", action="store_true", help="(re)write the seeded CI series file")
    args = ap.parse_args(argv)

    try:
        if args.check:
            problem = check_file(repo, repo / STATS_REL)
            if problem:
                print(f"portfolio_stats: {problem}", file=sys.stderr)
                return 1
            print("portfolio_stats: ok")
            return 0
        if args.seed_ci:
            (repo / CI_REL).write_text(render(seed_ci()), encoding="utf-8")
            return 0
        if args.refresh_ci:
            date = args.date or dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d")
            doc = refresh_ci(repo / CI_REL, date, gh or run_gh)
            (repo / CI_REL).write_text(render(doc), encoding="utf-8")
            return 0
        text = render(compute(repo, args.rev))
        if args.out:
            target = (repo / args.out).resolve()
            if repo.resolve() not in target.parents:
                raise StatsError("--out must stay inside the repository")
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")
        else:
            sys.stdout.write(text)
        return 0
    except StatsError as exc:
        print(f"portfolio_stats: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
