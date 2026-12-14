"""Claims lint for portfolio product files (PF-002).

The portfolio's credibility rests on one rule: a page may only claim what the
repository can show.  A ``.product`` file (schema in ``code/specs/PF01-product-data-format.md``)
names a status, evidence badges with paths, and numbers.  This script refuses a
file when:

* a status, line or badge is outside the closed vocabulary of PF00 section 2.1;
* a ``paths`` or evidence path does not exist in the repository at HEAD;
* a product below ``Live`` lists no limitations;
* a ``Kernel-checked`` badge points at something that is not a ``.pif`` file;
* a ``{{stat:key}}`` token names a key that is not in ``portfolio-stats.json``;
* the JSON has the wrong shape (missing, unknown or mistyped fields).

Existence is checked against ``git ls-files`` (the index), never the working
tree, so the lint gives the same answer in a sparse checkout, where most of
``code/`` is simply not on disk, as it does in CI.

Usage::

    python3 -I code/scripts/portfolio_claims_lint.py [--stats PATH] [FILE.product ...]

With no files, every tracked ``code/sites/<site>/data/*.product`` file is linted
(test fixtures are excluded; the unit tests lint them by name).  Exit status is 0
when clean, 1 when any finding is reported, 2 on a usage error.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

REPO_ROOT = Path(__file__).resolve().parents[2]
STATS_REL = "code/sites/data/portfolio-stats.json"

# PF00 section 2.1: closed sets.  Changing one is a spec change (PF01), not a
# lint tweak: update both together.
STATUSES = ("Live", "Ready", "Prototype", "Research", "Spec")
BADGES = (
    "Tested",
    "Conformance",
    "Cross-language",
    "Cross-backend",
    "Property/Fuzz",
    "Kernel-checked",
    "Mirror",
    "Planned",
)
# PF00 section 2.2: the seven product lines.  The Factory is not a line.
LINES = (
    "Developer Infrastructure",
    "Trust & Security",
    "Languages & Compilers",
    "Interfaces & Apps",
    "Systems & Data",
    "Machines",
    "Learn",
)
DEMO_KINDS = ("app", "page", "video", "none")

SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
STAT_RE = re.compile(r"\{\{\s*stat:([^}\s]*)\s*\}\}")

# field -> (required, expected description); the closed key set of a product.
REQUIRED = ("slug", "name", "line", "status", "evidence", "pitch", "why", "how", "demo",
            "commands", "limitations", "timeline", "paths", "builtFrom", "usedBy", "posts")
# Optional fields (PF-021): a product with a documentation site lists its pages.
OPTIONAL = ("docs", "showcase", "screenshots", "measuredAt")
# Optional ``screenshots`` (PF01 section 7): reproducible images for the page.
SCREENSHOT_KEYS = {"src", "alt", "caption", "width", "height", "commit", "command"}
SCREENSHOT_ROOT = "code/sites/products/data/screenshots"
SCREENSHOT_EXTENSIONS = (".png", ".svg", ".jpg", ".jpeg")
COMMIT_RE = re.compile(r"^[0-9a-f]{7,40}$")
# Optional ``measuredAt`` (PF01 section 9): when the record's numbers were
# last checked.  A record without it falls back to the seed snapshot date, so a
# stamp earlier than that would only make the page look staler.
SEED_SNAPSHOT_DATE = "2026-11-30"
# Whole-string, ASCII-only patterns for the stamp, so the lint agrees exactly
# with model.ts: Python's ``$`` also matches before a trailing newline and
# ``\d`` matches non-ASCII digits, and JavaScript's do neither.
MEASURED_SHA_RE = re.compile(r"[0-9a-f]{7,40}")
MEASURED_DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
DOC_KEYS = {"slug", "title", "source", "description", "sections"}
DOC_PART_KEYS = {"path", "heading", "sections"}


@dataclass(frozen=True)
class Finding:
    """One problem, with a stable rule id so tests and humans can name it."""

    file: str
    rule: str
    message: str

    def __str__(self) -> str:
        return f"{self.file}: [{self.rule}] {self.message}"


def tracked_files(repo: Path) -> set[str]:
    """Every path in the git index (sparse-checkout safe)."""
    proc = subprocess.run(
        ["git", "-C", str(repo), "ls-files", "-z"], capture_output=True, check=False
    )
    if proc.returncode != 0:
        raise RuntimeError("git ls-files failed: " + proc.stderr.decode("utf-8", "replace"))
    return {p.decode("utf-8", "surrogateescape") for p in proc.stdout.split(b"\0") if p}


def path_exists(path: str, files: set[str], dirs: set[str]) -> bool:
    """True if ``path`` is a tracked file or a directory containing one."""
    return path.rstrip("/") in files or path.rstrip("/") in dirs


def directories_of(files: set[str]) -> set[str]:
    dirs: set[str] = set()
    for f in files:
        parent = PurePosixPath(f).parent
        while str(parent) not in (".", ""):
            if str(parent) in dirs:
                break
            dirs.add(str(parent))
            parent = parent.parent
    return dirs


def safe_repo_path(path: str) -> str | None:
    """Reason a path is unacceptable (absolute, traversal, backslash), else None."""
    if not path or path != path.strip():
        return "empty or padded with whitespace"
    if "\\" in path or "\0" in path:
        return "contains a backslash or NUL"
    if path.startswith("/") or re.match(r"^[A-Za-z]:", path):
        return "is absolute"
    if ".." in PurePosixPath(path).parts:
        return "contains '..'"
    return None


def stat_keys(stats: dict) -> set[str]:
    """Dotted keys of every scalar in the stats document: ``counts.packages``."""
    keys: set[str] = set()

    def walk(prefix: str, node: object) -> None:
        if isinstance(node, dict):
            for k, v in node.items():
                walk(f"{prefix}.{k}" if prefix else k, v)
        elif isinstance(node, (int, float, str)) and not isinstance(node, bool):
            keys.add(prefix)

    walk("", stats)
    return keys


def _strings(node: object):
    """Every string in a JSON value, depth first (for ``{{stat:}}`` scanning)."""
    if isinstance(node, str):
        yield node
    elif isinstance(node, dict):
        for v in node.values():
            yield from _strings(v)
    elif isinstance(node, list):
        for v in node:
            yield from _strings(v)


def _is_str(x: object) -> bool:
    return isinstance(x, str) and x.strip() != ""


def _check_showcase(value: object, bad: Callable[[str, str], None]) -> None:
    """The bounded, plain-text introduction from PF01 section 8."""
    keys = {"eyebrow", "headline", "summary", "benefits", "workflow"}
    if not isinstance(value, dict) or set(value) != keys:
        bad("PC-02", "showcase must have exactly eyebrow, headline, summary, benefits, workflow")
        return

    def text(value: object, where: str) -> None:
        if not _is_str(value) or (isinstance(value, str) and STAT_RE.search(value)):
            bad("PC-02", f"{where} must be non-empty plain text without stat tokens")

    for key in ("eyebrow", "headline", "summary"):
        text(value[key], f"showcase.{key}")
    for key in ("benefits", "workflow"):
        items = value[key]
        if not isinstance(items, list) or not 2 <= len(items) <= 6:
            bad("PC-02", f"showcase.{key} must have two to six entries")
            continue
        for i, item in enumerate(items):
            at = f"showcase.{key}[{i}]"
            if not isinstance(item, dict) or set(item) != {"title", "body"}:
                bad("PC-02", f"{at} must have exactly title and body")
                continue
            text(item["title"], f"{at}.title")
            text(item["body"], f"{at}.body")


def _check_docs(docs: object, files: set[str], dirs: set[str], bad: Callable[[str, str], None]) -> None:
    """The optional ``docs`` list: each entry names a tracked ``.md`` file, a list of them, or a generator."""
    if not isinstance(docs, list) or not docs:
        bad("PC-02", "docs must be a non-empty list")
        return
    seen: set[str] = set()
    for i, entry in enumerate(docs):
        where = f"docs[{i}]"
        if not isinstance(entry, dict) or not DOC_KEYS >= set(entry) >= {"slug", "title", "source"}:
            bad("PC-02", f"{where} must be an object with slug, title, source (and optionally description, sections)")
            continue
        slug = entry["slug"]
        if not (isinstance(slug, str) and SLUG_RE.match(slug)) or slug == "index":
            bad("PC-02", f"{where}.slug {slug!r} must be lowercase words joined by dashes and not 'index'")
        elif slug in seen:
            bad("PC-02", f"{where}.slug {slug!r} is used twice")
        else:
            seen.add(slug)
        if not _is_str(entry["title"]):
            bad("PC-02", f"{where}.title must be a non-empty string")
        source = entry["source"]
        if isinstance(source, str):
            _check_doc_path(f"{where}.source", source, files, dirs, bad)
        elif isinstance(source, list) and source:
            for j, part in enumerate(source):
                if not isinstance(part, dict) or not DOC_PART_KEYS >= set(part) >= {"path"}:
                    bad("PC-02", f"{where}.source[{j}] must be an object with path (and optionally heading, sections)")
                elif not isinstance(part["path"], str):
                    bad("PC-02", f"{where}.source[{j}].path must be a string")
                else:
                    _check_doc_path(f"{where}.source[{j}].path", part["path"], files, dirs, bad)
        elif isinstance(source, dict) and set(source) == {"generated"} and _is_str(source["generated"]):
            pass
        else:
            bad("PC-02", f"{where}.source must be a .md path, a non-empty list of parts, or {{\"generated\": id}}")


def _check_screenshots(
    shots: object, slug: object, files: set[str], dirs: set[str], bad: Callable[[str, str], None]
) -> None:
    """The optional ``screenshots`` list: reproducible, tracked, in the allowed directory."""
    if not isinstance(shots, list) or not shots:
        bad("PC-02", "screenshots must be a non-empty list")
        return
    seen: set[str] = set()
    for i, entry in enumerate(shots):
        where = f"screenshots[{i}]"
        if not isinstance(entry, dict) or set(entry) != SCREENSHOT_KEYS:
            bad("PC-02", f"{where} must be an object with exactly {', '.join(sorted(SCREENSHOT_KEYS))}")
            continue
        for key in ("alt", "caption", "command"):
            if not _is_str(entry[key]):
                bad("PC-02", f"{where}.{key} must be a non-empty string")
        for key in ("width", "height"):
            value = entry[key]
            if isinstance(value, bool) or not isinstance(value, int) or value <= 0:
                bad("PC-02", f"{where}.{key} must be a positive integer")
        commit = entry["commit"]
        if not (isinstance(commit, str) and COMMIT_RE.match(commit)):
            bad("PC-02", f"{where}.commit must be 7 to 40 lowercase hex digits")
        src = entry["src"]
        if not isinstance(src, str):
            bad("PC-02", f"{where}.src must be a string")
            continue
        reason = safe_repo_path(src)
        if reason:
            bad("PC-09", f"{where}.src {src!r} {reason}")
            continue
        directory = f"{SCREENSHOT_ROOT}/{slug}/"
        if not src.startswith(directory) or "/" in src[len(directory):] or src == directory:
            bad("PC-02", f"{where}.src {src!r} must be a file directly inside {directory}")
        if not src.lower().endswith(SCREENSHOT_EXTENSIONS):
            bad("PC-02", f"{where}.src {src!r} must end in {', '.join(SCREENSHOT_EXTENSIONS)}")
        if src in seen:
            bad("PC-02", f"{where}.src {src!r} is listed twice")
        seen.add(src)
        if not path_exists(src, files, dirs):
            bad("PC-10", f"{where}.src {src!r} does not exist in the repository at HEAD")


def _check_measured_at(value: object, bad: Callable[[str, str], None]) -> None:
    """The optional ``measuredAt`` stamp: exactly a commit id and an ISO date."""
    if not isinstance(value, dict) or set(value) != {"sha", "date"}:
        bad("PC-02", "measuredAt must be an object with exactly sha, date")
        return
    sha, date = value["sha"], value["date"]
    if not (isinstance(sha, str) and MEASURED_SHA_RE.fullmatch(sha)):
        bad("PC-02", "measuredAt.sha must be 7 to 40 lowercase hex digits")
    if not (isinstance(date, str) and MEASURED_DATE_RE.fullmatch(date)):
        bad("PC-02", "measuredAt.date must be YYYY-MM-DD")
    elif date < SEED_SNAPSHOT_DATE:
        bad("PC-02", f"measuredAt.date must not be earlier than the seed snapshot {SEED_SNAPSHOT_DATE}")


def _check_doc_path(where: str, path: str, files: set[str], dirs: set[str], bad: Callable[[str, str], None]) -> None:
    """A docs source must be a safe, tracked Markdown file."""
    if not path.endswith(".md"):
        bad("PC-02", f"{where} {path!r} must be a .md file")
        return
    _check_path(where, path, files, dirs, bad)


def lint_product(
    name: str,
    product: object,
    files: set[str],
    stats_keys: set[str] | Callable[[], set[str]],
    dirs: set[str] | None = None,
) -> list[Finding]:
    """Lint one parsed product.  ``name`` is only used to label findings."""
    dirs = directories_of(files) if dirs is None else dirs
    out: list[Finding] = []

    def bad(rule: str, msg: str) -> None:
        out.append(Finding(name, rule, msg))

    if not isinstance(product, dict):
        return [Finding(name, "PC-01", "top level must be a JSON object")]

    for key in REQUIRED:
        if key not in product:
            bad("PC-01", f"missing field {key!r}")
    for key in product:
        if key not in REQUIRED and key not in OPTIONAL:
            bad("PC-01", f"unknown field {key!r}")

    # --- scalar fields -----------------------------------------------------
    slug = product.get("slug")
    if "slug" in product and not (isinstance(slug, str) and SLUG_RE.match(slug)):
        bad("PC-02", f"slug {slug!r} must be lowercase words joined by dashes")
    for key in ("name", "pitch", "why"):
        if key in product and not _is_str(product[key]):
            bad("PC-02", f"{key} must be a non-empty string")
    line = product.get("line")
    if "line" in product and line not in LINES:
        bad("PC-03", f"line {line!r} is not one of {list(LINES)}")
    status = product.get("status")
    if "status" in product and status not in STATUSES:
        bad("PC-04", f"status {status!r} is not one of {list(STATUSES)}")

    # --- evidence ----------------------------------------------------------
    evidence = product.get("evidence")
    if "evidence" in product:
        if not isinstance(evidence, list):
            bad("PC-02", "evidence must be a list")
        else:
            for i, item in enumerate(evidence):
                where = f"evidence[{i}]"
                if not isinstance(item, dict) or set(item) != {"badge", "path", "note"}:
                    bad("PC-02", f"{where} must be an object with exactly badge, path, note")
                    continue
                badge, path = item["badge"], item["path"]
                if badge not in BADGES:
                    bad("PC-05", f"{where}.badge {badge!r} is not one of {list(BADGES)}")
                if not _is_str(item["note"]):
                    bad("PC-02", f"{where}.note must be a non-empty string")
                if not isinstance(path, str):
                    bad("PC-02", f"{where}.path must be a string")
                    continue
                _check_path(f"{where}.path", path, files, dirs, bad)
                if badge == "Kernel-checked" and not path.endswith(".pif"):
                    bad("PC-07", f"{where}: Kernel-checked evidence must be a .pif file, got {path!r}")

    # --- lists of paths / strings -----------------------------------------
    paths = product.get("paths")
    if "paths" in product:
        if not isinstance(paths, list) or not paths:
            bad("PC-02", "paths must be a non-empty list")
        else:
            for i, p in enumerate(paths):
                if not isinstance(p, str):
                    bad("PC-02", f"paths[{i}] must be a string")
                else:
                    _check_path(f"paths[{i}]", p, files, dirs, bad)

    limitations = product.get("limitations")
    if "limitations" in product:
        if not isinstance(limitations, list) or not all(_is_str(x) for x in limitations):
            bad("PC-02", "limitations must be a list of non-empty strings")
        elif status in STATUSES and status != "Live" and not limitations:
            bad("PC-06", f"status {status!r} is below Live and needs at least one limitation")

    for key in ("how", "posts"):
        if key in product and (
            not isinstance(product[key], list) or not all(_is_str(x) for x in product[key])
        ):
            bad("PC-02", f"{key} must be a list of non-empty strings")
    for key in ("builtFrom", "usedBy"):
        if key in product and (
            not isinstance(product[key], list)
            or not all(isinstance(x, str) and SLUG_RE.match(x) for x in product[key])
        ):
            bad("PC-02", f"{key} must be a list of product slugs")

    # --- docs (optional, PF-021) -------------------------------------------
    if "docs" in product:
        _check_docs(product["docs"], files, dirs, bad)
    if "showcase" in product:
        _check_showcase(product["showcase"], bad)

    # --- screenshots (optional, PF01 section 7) -----------------------------
    if "screenshots" in product:
        _check_screenshots(product["screenshots"], product.get("slug"), files, dirs, bad)

    # --- measuredAt (optional, PF01 section 9) -------------------------------
    if "measuredAt" in product:
        _check_measured_at(product["measuredAt"], bad)

    # --- demo, commands, timeline -----------------------------------------
    demo = product.get("demo")
    if "demo" in product:
        if not isinstance(demo, dict) or set(demo) != {"kind", "href", "label"}:
            bad("PC-02", "demo must be an object with exactly kind, href, label")
        else:
            if demo["kind"] not in DEMO_KINDS:
                bad("PC-02", f"demo.kind {demo['kind']!r} is not one of {list(DEMO_KINDS)}")
            if not isinstance(demo["href"], str) or not isinstance(demo["label"], str):
                bad("PC-02", "demo.href and demo.label must be strings")
            elif demo["kind"] != "none" and not (demo["href"] and demo["label"]):
                bad("PC-02", "demo.href and demo.label are required unless kind is 'none'")

    commands = product.get("commands")
    if "commands" in product and (
        not isinstance(commands, list)
        or not all(
            isinstance(c, dict) and set(c) == {"cmd", "expected"} and _is_str(c["cmd"])
            and isinstance(c["expected"], str)
            for c in commands
        )
    ):
        bad("PC-02", "commands must be a list of {cmd, expected} with non-empty cmd")

    timeline = product.get("timeline")
    if "timeline" in product and (
        not isinstance(timeline, list)
        or not all(
            isinstance(t, dict) and set(t) == {"pr", "date", "note"}
            and isinstance(t["pr"], int) and not isinstance(t["pr"], bool) and t["pr"] > 0
            and isinstance(t["date"], str) and DATE_RE.match(t["date"])
            and _is_str(t["note"])
            for t in timeline
        )
    ):
        bad("PC-02", "timeline must be a list of {pr: positive int, date: YYYY-MM-DD, note}")

    # --- {{stat:key}} tokens ----------------------------------------------
    tokens = [k for text in _strings(product) for k in STAT_RE.findall(text)]
    if tokens:
        # The stats file is loaded only now, when a token needs it, so a product
        # with no tokens never depends on portfolio-stats.json existing.
        try:
            known = stats_keys() if callable(stats_keys) else stats_keys
        except (OSError, ValueError) as exc:
            bad("PC-11", f"{{{{stat:...}}}} tokens need portfolio-stats.json but it cannot be loaded: {exc}")
            known = None
        for key in tokens:
            if known is not None and key not in known:
                bad("PC-08", f"{{{{stat:{key}}}}} is not a key of portfolio-stats.json")
    return out


def _check_path(label: str, path: str, files: set[str], dirs: set[str], bad) -> None:
    reason = safe_repo_path(path)
    if reason:
        bad("PC-09", f"{label} {path!r} {reason}")
    elif not path_exists(path, files, dirs):
        bad("PC-10", f"{label} {path!r} does not exist in the repository at HEAD")


def lint_file(
    path: Path, files: set[str], stats_keys: set[str] | Callable[[], set[str]], dirs: set[str] | None = None
) -> list[Finding]:
    """Read, parse and lint one ``.product`` file."""
    name = str(path)
    try:
        product = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError) as exc:
        return [Finding(name, "PC-00", f"cannot read: {exc}")]
    except ValueError as exc:
        return [Finding(name, "PC-00", f"invalid JSON: {exc}")]
    findings = lint_product(name, product, files, stats_keys, dirs)
    slug = product.get("slug") if isinstance(product, dict) else None
    if path.suffix == ".product" and isinstance(slug, str) and slug != path.stem:
        findings.append(Finding(name, "PC-02", f"slug {slug!r} must equal the file name {path.stem!r}"))
    return findings


def load_stats_keys(path: Path) -> set[str]:
    return stat_keys(json.loads(path.read_text(encoding="utf-8")))


def is_site_product(relpath: str) -> bool:
    """True for a published product file: ``code/sites/<site>/data/<slug>.product``.

    The default run lints only what a site publishes.  Test fixtures (for
    example ``code/scripts/tests/fixtures/portfolio_claims/*.product``) are
    deliberately invalid and are linted by the unit tests, which name them
    explicitly; scanning them here would make the repository check fail on
    its own negative examples.
    """
    parts = relpath.split("/")
    return (
        len(parts) == 5
        and parts[0] == "code"
        and parts[1] == "sites"
        and parts[3] == "data"
        and parts[4].endswith(".product")
    )


def main(argv: list[str] | None = None, repo: Path = REPO_ROOT) -> int:
    ap = argparse.ArgumentParser(description="Lint portfolio .product files.")
    ap.add_argument("files", nargs="*", help="product files (default: every tracked code/sites/<site>/data/*.product)")
    ap.add_argument("--stats", help=f"stats JSON (default {STATS_REL})")
    args = ap.parse_args(argv)

    try:
        files = tracked_files(repo)
    except RuntimeError as exc:
        print(f"portfolio_claims_lint: {exc}", file=sys.stderr)
        return 2
    targets = [Path(f) for f in args.files] or [
        repo / f for f in sorted(files) if is_site_product(f)
    ]
    if not targets:  # nothing to check: do not demand a stats file yet
        print("portfolio_claims_lint: ok (no product files)")
        return 0
    stats_path = Path(args.stats) if args.stats else repo / STATS_REL
    cache: list[set[str]] = []

    def keys() -> set[str]:
        if not cache:
            cache.append(load_stats_keys(stats_path))
        return cache[0]

    dirs = directories_of(files)
    findings = [f for t in targets for f in lint_file(t, files, keys, dirs)]
    for f in findings:
        print(f, file=sys.stderr)
    if not findings:
        print(f"portfolio_claims_lint: ok ({len(targets)} product file(s))")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
