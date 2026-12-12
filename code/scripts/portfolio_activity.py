"""Activity feed generator for the portfolio site (PF-019, "Now building").

The /factory/ page shows what the factory is working on right now, and each
product page shows its latest changes.  Nothing on those pages is written by
hand: this script reads the repository's own history and writes one JSON file,
``code/sites/data/portfolio-activity.json``, that the site renders.

What it reads (all from git objects at one commit, no network, no clock)
=======================================================================

``git log --first-parent`` on the ``--as-of`` commit for the last ``--days``
days (default 14).  This repository squash-merges, so one first-parent commit
is one pull request and its subject ends in ``(#NNNNN)``.  The window is
measured back from the as-of commit's own timestamp, never from "now", so the
same commit always produces the same bytes.

For each commit it records the pull request, the subject as the title, the
date, and which specs, backlog rows and products it belongs to:

* **Spec and backlog IDs.**  Tokens such as ``KILN04``, ``PF-046`` or ``N1``
  are pulled from the subject and body.  A token *resolves* only when a file
  in ``code/specs`` with that ID prefix exists (a spec) or a table row with
  that ID exists in exactly one ``*BACKLOG*`` file under ``code/specs`` (a
  backlog row).  A resolved ID carries the file it resolved to; a token whose
  letters match a known family (``KILN``) but whose number matches nothing is
  kept as plain text with no link; every other token (``SHA-256``, ``UTF-8``)
  is dropped.  The feed therefore never invents a link.
* **Products.**  Each ``code/sites/products/data/*.product`` file lists the
  paths that make up that product.  A commit belongs to a product when it
  touches one of those paths or names a spec ID whose letters (``KILN``) are
  the letters of a spec the product lists.
* **In progress.**  Backlog table rows whose status cell says "in progress",
  "PR pending", "open PR" or similar.

It also builds the "Recently learned" lessons list: every ``lessons.d`` file
*added* in the window, with the other files the same change touched (so the
page can show that a mistake and its fix landed together) and any later
commit in the window that cites the lesson by file name or exact title.

Privacy
=======

Author names and e-mail addresses are never written.  The author e-mail is
read once, only to recognise bot commits (dependabot), which are grouped into
one count instead of being listed.  Every string that will be published is
checked for absolute home paths, e-mail addresses and the private wordlist
(``PORTFOLIO_PRIVATE_WORDLIST``, the same file the privacy lint uses); a title
that fails is replaced by a fixed placeholder, never repeated.

Usage::

    python3 -I code/scripts/portfolio_activity.py [--as-of COMMIT] [--days N]
                                                  [--repo DIR] [--out FILE | --check]

Exit status: 0 written (or in sync under ``--check``), 1 stale under
``--check``, 2 usage or repository error.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import unicodedata
from datetime import UTC, datetime
from pathlib import Path, PurePosixPath

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_REL = "code/sites/data/portfolio-activity.json"
PRODUCTS_DIR = "code/sites/products/data"
SPECS_DIR = "code/specs"
SCHEMA_VERSION = 1
DEFAULT_DAYS = 14
WORDLIST_ENV = "PORTFOLIO_PRIVATE_WORDLIST"
PLACEHOLDER = "[withheld by the privacy lint]"
MAX_TITLE = 200
MAX_STATUS_TEXT = 200

PR_SUFFIX = re.compile(r"\(#(\d+)\)\s*$")
ID_TOKEN = re.compile(r"\b([A-Z]{1,6})-?([0-9]{1,4}[a-z]?)\b")
SPEC_FILE = re.compile(r"^([A-Za-z]+)-?([0-9]+[a-z]?)(?=[-_.])")
ROW_ID = re.compile(r"[A-Za-z][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*")
IN_PROGRESS = re.compile(r"in[ -]progress|pr pending|open pr|pr open|in flight|in review", re.IGNORECASE)
HOME_PATH = re.compile(r"/Users/[^\s/\\\"'`<>:]+|/home/[^\s/\\\"'`<>:]+|[A-Za-z]:[\\/]+Users[\\/]+[^\s/\\\"'`<>:]+|~/")
EMAIL = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+")

CODE_SUFFIXES = frozenset(
    [".go", ".rs", ".py", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".rb", ".ex", ".exs", ".lua", ".pl", ".pm", ".hs", ".ml", ".mli", ".swift", ".dart", ".java", ".kt", ".cs", ".fs", ".c", ".h", ".cpp", ".hpp", ".cc", ".zig", ".star", ".sql", ".grammar", ".tokens", ".css", ".html"]
)
CONFIG_SUFFIXES = frozenset([".json", ".yml", ".yaml", ".toml", ".cfg", ".ini", ".lock", ".txt", ".product", ".page", ".warrant"])
CHANGE_KINDS = ("CI workflow", "BUILD file", "tests", "script", "code", "config")
SUMMARY_ORDER = ("CI workflow", "BUILD file", "tests", "script", "code", "config", "spec", "docs", "other")
TEST_PATH = re.compile(
    r"(^|/)(tests?|__tests__|testdata|fixtures?)(/|$)|(^|/)test_[^/]*$|_test\.[A-Za-z]+$|\.test\.[A-Za-z]+$|_spec\.[A-Za-z]+$|Tests?\.[A-Za-z]+$"
)


class ActivityError(Exception):
    """The repository or an argument is unusable; the message says why."""


# --------------------------------------------------------------------------
# git access
# --------------------------------------------------------------------------


MAX_DAYS = 3650  # ten years: beyond this the window arithmetic only invites overflow


def git(repo: Path, *args: str) -> str:
    """Run git in ``repo`` and return stdout; raise ActivityError on failure."""

    try:
        done = subprocess.run(
            ["git", "-C", str(repo), *args],
            check=True,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    except (subprocess.CalledProcessError, FileNotFoundError) as error:
        detail = getattr(error, "stderr", "") or str(error)
        raise ActivityError(f"git {' '.join(args[:3])} failed: {detail.strip()[:200]}") from error
    return done.stdout


def show(repo: Path, sha: str, path: str) -> str | None:
    """File contents at ``sha``, or None when the file does not exist there."""

    try:
        return git(repo, "show", f"{sha}:{path}")
    except ActivityError:
        return None


def list_tree(repo: Path, sha: str, directory: str) -> list[str]:
    """Every tracked path under ``directory`` at ``sha``, sorted."""

    out = git(repo, "ls-tree", "-r", "--name-only", sha, "--", directory)
    return sorted(line for line in out.splitlines() if line)


# --------------------------------------------------------------------------
# privacy
# --------------------------------------------------------------------------


def load_wordlist(env: dict[str, str] | None = None) -> list[str]:
    """The private wordlist, lower-cased; set-but-unreadable is an error (fail closed)."""

    source = os.environ if env is None else env
    name = source.get(WORDLIST_ENV, "")
    if not name:
        return []
    try:
        lines = Path(name).read_text(encoding="utf-8").splitlines()
    except OSError as error:
        raise ActivityError(f"{WORDLIST_ENV} is set but unreadable: {error.strerror}") from error
    return [line.strip().lower() for line in lines if line.strip() and not line.strip().startswith("#")]


def scrub(text: str) -> str:
    """Drop invisible control (Cc) and format (Cf) characters.

    Commit subjects and lesson titles are free text: a byte-order mark, a
    zero-width space or a bidi override can arrive from any editor or agent
    (2026-12-03: a squash subject on main began with U+FEFF). The site renderer
    rejects such characters outright, so the generator removes them here and
    the published feed stays renderable. Visible text is never changed.
    """

    return "".join(ch for ch in text if unicodedata.category(ch) not in ("Cc", "Cf"))


def is_clean(text: str, wordlist: list[str]) -> bool:
    """True when ``text`` has no home path, e-mail address or wordlist term."""

    if HOME_PATH.search(text) or EMAIL.search(text):
        return False
    lowered = text.lower()
    return not any(word in lowered for word in wordlist)


# --------------------------------------------------------------------------
# commits
# --------------------------------------------------------------------------


class Commit:
    """One first-parent commit in the window."""

    def __init__(self, sha: str, ts: int, bot: bool, subject: str, body: str, files: list[str]) -> None:
        self.sha = sha
        self.ts = ts
        self.bot = bot
        self.subject = subject
        self.body = body
        self.files = files
        match = PR_SUFFIX.search(subject)
        self.pr = int(match.group(1)) if match else None
        self.title = scrub(PR_SUFFIX.sub("", subject)).strip()

    @property
    def text(self) -> str:
        return f"{self.subject}\n{self.body}"


def read_commits(repo: Path, sha: str, since_ts: int) -> list[Commit]:
    """First-parent commits at or after ``since_ts``, newest first, with their files."""

    since = datetime.fromtimestamp(since_ts, UTC).strftime("%Y-%m-%dT%H:%M:%S+0000")
    # NUL-delimited: a commit message can contain almost any byte except NUL,
    # so NUL is the one separator a hostile message cannot forge.  Each record
    # is  NUL sha NUL ts NUL email NUL subject NUL body NUL  followed by the
    # --name-only file list up to the next record's leading NUL.
    out = git(
        repo, "log", "--first-parent", "--no-renames", f"--since={since}", "--name-only",
        "--format=%x00%H%x00%ct%x00%ae%x00%s%x00%b%x00", sha,
    )
    commits: list[Commit] = []
    parts = out.split("\x00")[1:]
    for k in range(0, len(parts) - 5, 6):
        csha, cts, email, subject, body, tail = parts[k:k + 6]
        # A record that does not parse is skipped rather than raised on: one odd
        # commit must not take down the whole feed.
        if not re.fullmatch(r"[0-9a-f]{40}", csha) or not cts.isdigit():
            continue
        if int(cts) < since_ts:
            continue
        files = sorted(line for line in tail.splitlines() if line.strip())
        bot = "dependabot" in email.lower() or "[bot]" in email.lower()
        commits.append(Commit(csha, int(cts), bot, subject.strip(), body.strip(), files))
    return commits


# --------------------------------------------------------------------------
# spec and backlog index
# --------------------------------------------------------------------------


def id_key(letters: str, digits: str) -> str:
    """``PF`` + ``-046`` and ``PF046`` are the same ID."""

    return f"{letters.upper()}{digits.upper()}"


class Index:
    """What IDs exist: spec files by ID, backlog rows by ID."""

    def __init__(self) -> None:
        self.specs: dict[str, str] = {}
        self.rows: dict[str, set[str]] = {}
        self.prefixes: set[str] = set()
        self.in_progress: list[dict[str, str]] = []

    def resolve(self, key: str) -> str | None:
        """The spec file for ``key``, else the one backlog file that has a row for it."""

        if key in self.specs:
            return self.specs[key]
        files = self.rows.get(key, set())
        return next(iter(files)) if len(files) == 1 else None


def parse_backlog(text: str, path: str) -> list[dict[str, str]]:
    """Table rows whose first cell looks like an ID: id, status text, work text, in-progress flag."""

    rows = []
    for line in text.splitlines():
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        row_id = re.sub(r"[`*]", "", cells[0])
        if len(cells) < 2 or not ROW_ID.fullmatch(row_id) or not any(c.isdigit() for c in row_id):
            continue
        work = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", cells[2] if len(cells) > 2 else cells[1])
        work = re.sub(r"[`*]", "", work)
        rows.append({
            "id": row_id,
            "file": path,
            "status": re.sub(r"[`*]", "", cells[1])[:MAX_STATUS_TEXT].rstrip(),
            "text": work[:MAX_STATUS_TEXT].rstrip(),
            "active": "yes" if any(IN_PROGRESS.search(cell) for cell in cells[1:4]) else "",
        })
    return rows


def build_index(repo: Path, sha: str) -> Index:
    index = Index()
    for path in list_tree(repo, sha, SPECS_DIR):
        name = PurePosixPath(path).name
        if "BACKLOG" in path:
            text = show(repo, sha, path)
            for row in parse_backlog(text or "", path):
                match = ROW_ID.fullmatch(row["id"])
                parts = re.fullmatch(r"([A-Za-z]+)-?([0-9]+[a-z]?)", row["id"]) if match else None
                if parts is None:
                    continue
                key = id_key(parts.group(1), parts.group(2))
                index.rows.setdefault(key, set()).add(path)
                index.prefixes.add(parts.group(1).upper())
                if row["active"]:
                    index.in_progress.append(row)
            continue
        spec = SPEC_FILE.match(name)
        if spec:
            key = id_key(spec.group(1), spec.group(2))
            index.specs.setdefault(key, path)
            index.prefixes.add(spec.group(1).upper())
    index.in_progress.sort(key=lambda r: (r["file"], r["id"]))
    return index


def standalone(text: str, match: re.Match[str]) -> bool:
    """Is the token an ID in its own right, not a piece of a longer name?

    ``PAR-W15-A`` is one name and must not be read as the spec ``W15``;
    ``N1-planned`` is a word.  A hyphen before the token is allowed only in a
    range such as ``DAW01-DAW06`` (a digit before the hyphen), and a hyphen
    after it only when another ID follows.
    """

    before = text[: match.start()]
    after = text[match.end():]
    if before.endswith("-") and not (len(before) > 1 and before[-2].isdigit()):
        return False
    if after.startswith("-"):
        return ID_TOKEN.match(after[1:]) is not None
    return True


def extract_ids(text: str, index: Index) -> list[dict[str, object]]:
    """Resolved and known-family IDs in ``text``, first mention first, no duplicates."""

    found: list[dict[str, object]] = []
    seen: set[str] = set()
    for match in ID_TOKEN.finditer(text):
        if not standalone(text, match):
            continue
        letters, digits = match.group(1), match.group(2)
        key = id_key(letters, digits)
        if key in seen:
            continue
        path = index.resolve(key)
        # An unresolved token is kept as plain text only when it is clearly one of
        # our families: two or more letters that start a known spec or backlog ID.
        # One-letter prefixes (P0, S11) are too common in ordinary prose.
        if path is None and (len(letters) < 2 or letters.upper() not in index.prefixes):
            continue
        seen.add(key)
        found.append({"id": match.group(0), "key": key, "path": path})
    return found


# --------------------------------------------------------------------------
# products
# --------------------------------------------------------------------------


def load_products(repo: Path, sha: str) -> list[dict[str, object]]:
    """Each product's slug, name, line, paths and spec-ID letters, from its .product file."""

    products = []
    for path in list_tree(repo, sha, PRODUCTS_DIR):
        if not path.endswith(".product") or "/" in path[len(PRODUCTS_DIR) + 1:]:
            continue
        raw = json.loads(show(repo, sha, path) or "{}")
        paths = sorted({*raw.get("paths", []), *(e["path"] for e in raw.get("evidence", []))})
        letters = set()
        for item in paths:
            match = SPEC_FILE.match(PurePosixPath(item).name) if item.startswith(f"{SPECS_DIR}/") else None
            if match:
                letters.add(match.group(1).upper())
        products.append({
            "slug": raw["slug"], "name": raw["name"], "line": raw["line"],
            "paths": paths, "letters": sorted(letters),
        })
    return sorted(products, key=lambda p: str(p["slug"]))


def match_products(commit: Commit, ids: list[dict[str, object]], products: list[dict[str, object]]) -> list[dict[str, object]]:
    """Products the commit belongs to, strongest match first (ties by slug)."""

    id_letters = {re.match(r"[A-Za-z]+", str(i["id"])).group(0).upper() for i in ids}  # type: ignore[union-attr]
    scored = []
    for product in products:
        paths = product["paths"]
        touched = sum(
            1 for f in commit.files if any(f == p or f.startswith(f"{p}/") for p in paths)  # type: ignore[union-attr]
        )
        named = len(id_letters & set(product["letters"]))  # type: ignore[arg-type]
        if touched or named:
            scored.append((-(touched + named), str(product["slug"]), product))
    scored.sort(key=lambda s: (s[0], s[1]))
    return [s[2] for s in scored]


# --------------------------------------------------------------------------
# lessons
# --------------------------------------------------------------------------


def classify(path: str) -> str | None:
    """What kind of change a file is, or None for files that say nothing (lessons, changelogs)."""

    name = PurePosixPath(path).name
    if path.startswith(("lessons.d/", "CHANGELOG.d/")) or name.startswith("CHANGELOG"):
        return None
    if path.startswith(".github/workflows/"):
        return "CI workflow"
    if name in ("BUILD", "BUILD_windows"):
        return "BUILD file"
    if TEST_PATH.search(path):
        return "tests"
    if path.startswith("code/scripts/") or name.endswith((".sh", ".ps1")):
        return "script"
    if path.startswith("code/specs/"):
        return "spec"
    suffix = PurePosixPath(path).suffix.lower()
    if suffix == ".md":
        return "docs"
    if suffix in CODE_SUFFIXES:
        return "code"
    if suffix in CONFIG_SUFFIXES:
        return "config"
    return "other"


def summarise_change(files: list[str]) -> dict[str, object]:
    """The "fixed in the same change" facts for the other files a lesson's PR touched."""

    kinds = [k for k in (classify(f) for f in files) if k is not None]
    present = [k for k in SUMMARY_ORDER if k in kinds]
    with_change = any(k in CHANGE_KINDS for k in present)
    text = ""
    if kinds:
        noun = "file" if len(kinds) == 1 else "files"
        text = ", ".join(f"+ {k}" for k in present) + f", {len(kinds)} {noun}"
    return {"files": len(kinds), "kinds": present, "text": text, "withChange": with_change}


def read_lessons(repo: Path, sha: str, since_ts: int, commits: list[Commit], wordlist: list[str]) -> dict[str, object]:
    """Lessons added in the window, newest first, with change summaries and later citations."""

    since = datetime.fromtimestamp(since_ts, UTC).strftime("%Y-%m-%dT%H:%M:%S+0000")
    out = git(
        repo, "log", "--first-parent", "--no-renames", "--diff-filter=A", f"--since={since}", "--name-only",
        "--format=%x01%H", sha, "--", "lessons.d",
    )
    by_sha = {c.sha: (i, c) for i, c in enumerate(commits)}
    added: dict[str, str] = {}
    for chunk in out.split("\x01")[1:]:
        csha, _, tail = chunk.partition("\n")
        for line in tail.splitlines():
            if re.fullmatch(r"lessons\.d/[^/]+\.md", line) and line != "lessons.d/_meta.md":
                added[line] = csha.strip()  # log is newest first, so the earliest add wins
    items = []
    for path, csha in added.items():
        if csha not in by_sha:
            continue
        text = show(repo, sha, path)
        if text is None:
            continue  # added and later removed
        position, commit = by_sha[csha]
        match = re.search(r"^# (.+?)\s*$", text, re.MULTILINE)
        cat = re.search(r"^category:[ \t]*(.*?)[ \t]*$", text.split("\n---\n", 1)[0], re.MULTILINE) if text.startswith("---\n") else None
        title = scrub(match.group(1) if match else PurePosixPath(path).stem)
        file = PurePosixPath(path).stem
        later = sorted({
            c.pr for c in commits[:position]
            if c.pr is not None and (f"lessons.d/{file}" in c.text or (len(title) >= 24 and title in c.text))
        })
        clean = is_clean(title, wordlist)
        items.append({
            "file": file,
            "title": title[:MAX_TITLE] if clean else PLACEHOLDER,
            "category": scrub(cat.group(1)) if cat and cat.group(1) else "Uncategorised",
            "date": day(commit.ts),
            "pr": commit.pr,
            "change": summarise_change([f for f in commit.files if f != path]),
            "appliedLater": later,
            "_ts": commit.ts,
        })
    items.sort(key=lambda i: (-int(i["_ts"]), str(i["file"])))  # type: ignore[call-overload]
    for item in items:
        del item["_ts"]
    with_change = sum(1 for i in items if i["change"]["withChange"])  # type: ignore[index]
    return {
        "added": len(items),
        "withChange": with_change,
        "sharePercent": int(100 * with_change / len(items) + 0.5) if items else 0,
        "laterCitations": sum(len(i["appliedLater"]) for i in items),  # type: ignore[arg-type]
        "items": items,
    }


# --------------------------------------------------------------------------
# assembly
# --------------------------------------------------------------------------


def day(ts: int) -> str:
    return datetime.fromtimestamp(ts, UTC).strftime("%Y-%m-%d")


def build(repo: Path, as_of: str, days: int, wordlist: list[str]) -> dict[str, object]:
    """The whole feed for ``as_of``; a pure function of the repository at that commit."""

    sha = git(repo, "rev-parse", "--verify", "--end-of-options", f"{as_of}^{{commit}}").strip()
    as_of_ts = int(git(repo, "show", "-s", "--format=%ct", sha).strip())
    since_ts = as_of_ts - days * 86400
    commits = read_commits(repo, sha, since_ts)
    index = build_index(repo, sha)
    products = load_products(repo, sha)

    items: list[dict[str, object]] = []
    bot_prs: list[int] = []
    bot_count = 0
    redacted = 0
    for commit in commits:
        if commit.bot:
            bot_count += 1
            if commit.pr is not None:
                bot_prs.append(commit.pr)
            continue
        if commit.title == "" or commit.title.lower().startswith("merge "):
            continue
        ids = extract_ids(commit.text, index)
        matched = match_products(commit, ids, products)
        title = commit.title[:MAX_TITLE]
        if not is_clean(commit.title, wordlist):
            title, ids, redacted = PLACEHOLDER, [], redacted + 1
        items.append({
            "pr": commit.pr,
            "title": title,
            "date": day(commit.ts),
            "ids": [{"id": i["id"], "path": i["path"]} for i in ids],
            "products": [p["slug"] for p in matched],
            "line": matched[0]["line"] if matched else None,
        })

    in_progress = [
        {"id": r["id"], "file": r["file"], "status": r["status"], "text": scrub(r["text"]) if is_clean(r["text"], wordlist) else PLACEHOLDER}
        for r in index.in_progress
    ]
    return {
        "schemaVersion": SCHEMA_VERSION,
        "asOf": sha,
        "asOfDate": day(as_of_ts),
        "windowDays": days,
        "summary": {
            "pullRequests": len(items),
            "botPullRequests": bot_count,
            "withheldTitles": redacted,
            "products": len({s for i in items for s in i["products"]}),  # type: ignore[attr-defined]
        },
        "items": items,
        "bots": {"label": "dependabot", "count": bot_count, "prs": sorted(bot_prs)},
        "inProgress": in_progress,
        "lessons": read_lessons(repo, sha, since_ts, commits, wordlist),
    }


def render_json(feed: dict[str, object]) -> str:
    return json.dumps(feed, indent=2, ensure_ascii=False) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--repo", type=Path, default=REPO_ROOT)
    parser.add_argument("--as-of", default="HEAD", help="commit to measure back from (default HEAD)")
    parser.add_argument("--days", type=int, default=DEFAULT_DAYS)
    parser.add_argument("--out", type=Path, default=None, help=f"default <repo>/{OUT_REL}")
    parser.add_argument("--check", action="store_true", help="change nothing; exit 1 if the file is stale")
    args = parser.parse_args(argv)
    if not 1 <= args.days <= MAX_DAYS:
        print(f"portfolio_activity: --days must be between 1 and {MAX_DAYS}", file=sys.stderr)
        return 2
    out = args.out or args.repo / OUT_REL
    try:
        text = render_json(build(args.repo, args.as_of, args.days, load_wordlist()))
    except ActivityError as error:
        print(f"portfolio_activity: {error}", file=sys.stderr)
        return 2
    if args.check:
        current = out.read_text(encoding="utf-8") if out.exists() else None
        if current != text:
            print(f"portfolio_activity: {out} is stale; regenerate it", file=sys.stderr)
            return 1
        print("portfolio_activity: in sync")
        return 0
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(text, encoding="utf-8")
    print(f"portfolio_activity: wrote {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
