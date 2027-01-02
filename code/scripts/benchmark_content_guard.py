#!/usr/bin/env python3
"""Fail CI when unpublishable benchmark item text reappears under code/.

Policy: code/specs/data/BENCHMARK-CONTENT-POLICY.md.

Why this exists
---------------
Some benchmark datasets (Humanity's Last Exam above all) ask that their items
never appear in training corpora, and several others have no licence that
permits redistribution.  A public repository is a training corpus.  We may
commit hashes and our own measurements; we may not commit item text, and (in
benchmark data directories) not item IDs either.

How it detects item text without storing any
--------------------------------------------
A text file is normalised to lowercase alphanumeric words.  Every window of
SHINGLE_WORDS consecutive words is hashed (SHA-256, first 8 bytes) and only
windows whose hash is divisible by SAMPLE_MOD are kept ("winnowing": the
decision depends only on the window, so the guard and the generator agree).
``benchmark_banned_shingles.txt`` stores those sampled hashes per item, never
the words.  A file that contains MIN_SHINGLE_HITS or more distinct sampled
shingles of one item is flagged.  Reflowing, re-quoting or JSON/JS escaping
does not defeat this, because normalisation strips punctuation and spacing.

Other rules
-----------
* FORBIDDEN_PATH_PATTERNS: paths of files that were removed and must not come back.
* ITEM_SHAPE: JSON that looks like a raw HLE item record (10-hex or 24-hex id +
  question + answer + category keys close together).
* ITEM_ID_REFS: official item IDs used as item references.  An ID next to a gold
  value or a result row identifies exactly which item a finding is about, so it
  is item-level content: reference items by a one-way hash or a letter.
  - Any 24-hex string is flagged inside benchmark data directories; elsewhere
    only on a line that also has an item word (answer, gold, question, hle,
    humanity, benchmark, item_id, exam), because nonces and Xcode object IDs
    are legitimately 24 hex.
  - Inside benchmark data directories (``data/adj<N>*``, ``data/e2-*``,
    ``data/*hle*``, ``*humanity*``, ``*last-exam*``; case-insensitive) any 10-23
    hex token that starts like an ObjectId (``6[2-9a-b]``) and mixes digits and
    letters is flagged, whatever the surrounding words.  A 10-hex token is
    exempt only when it directly follows a commit cue (``commit ``, ``sha ``,
    ``@``, ``/commit/``, ``merge ``).
  - Legitimate hex fixtures are exempted ONLY by exact repository path in
    ``benchmark_guard_allowlist.txt`` (one ``path :: reason`` per line; an entry
    whose file does not exist is an error).  In-file markers are never honoured.
* HLE_MARKERS: a dataset canary GUID, if one is ever added (none was present
  in the removed files; the tuple is empty on purpose).

Usage
-----
  benchmark_content_guard.py                 scan git-tracked files under code/
  benchmark_content_guard.py --root DIR      scan every file under DIR
  benchmark_content_guard.py --generate ITEMS.json > hashes
        ITEMS.json: [{"id": "hle:abc", "text": "..."}, ...]; prints hash lines.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

SHINGLE_WORDS = 8
SAMPLE_MOD = 4
MIN_SHINGLE_HITS = 3
MAX_FILE_BYTES = 16 * 1024 * 1024

HERE = Path(__file__).resolve().parent
HASH_FILE = HERE / "benchmark_banned_shingles.txt"

# Dataset canary GUIDs (a canary string in a file means the dataset leaked).
HLE_MARKERS: tuple[str, ...] = ()

FORBIDDEN_PATH_PATTERNS = [
    re.compile(p)
    for p in (
        r"adj99-hle100-run/items_100\.json$",
        r"adj99-hle100-run/batches/",
        r"adj87-hle-benchmark/(items_pilot|hle_pilot_results\w*)\.json$",
        r"adj88-hle-run10/(items_10|hle_run10_\w+)\.json$",
        r"e2-correctability/(cells|oracle)/",
        r"e2-correctability/items_e2\.json$",
        r"adj45-judges/judge_(payload|view)_medqa\.json$",
        # PMC case reports whose licence could not be verified (owner decision 2026-12-01).
        r"adj51/experiment2?/0[01]-(case-prose|ground-truth)\.txt$",
    )
]

ITEM_SHAPE = re.compile(
    r'"id"\s*:\s*"(?:[0-9a-f]{10}|[0-9a-f]{24})"\s*,\s*"question"\s*:.{0,20000}?"answer"\s*:'
    r'.{0,2000}?"category"\s*:',
    re.DOTALL,
)

BENCHMARK_DATA_DIR = re.compile(
    r"(?:^|/)data/(?:adj\d[^/]*|e2-[^/]*|[^/]*(?:hle|humanity|last-exam)[^/]*)/",
    re.IGNORECASE,
)
ALLOWLIST_FILE = HERE / "benchmark_guard_allowlist.txt"
REPO = HERE.parent.parent

# Boundaries are alphanumeric only ("_" is NOT a boundary: item_<id> must match).
_B0 = r"(?<![0-9A-Za-z])"
_B1 = r"(?![0-9A-Za-z])"
OID24_RE = re.compile(_B0 + r"[0-9a-f]{24}" + _B1, re.IGNORECASE)
# 10-23 hex with an ObjectId timestamp prefix (2022-2027), digits AND letters.
SCOPED_ID_RE = re.compile(_B0 + r"6[2-9ab][0-9a-f]{8,21}" + _B1, re.IGNORECASE)
# Outside benchmark data directories a 24-hex token is flagged only when the same
# line talks about benchmark items (crypto nonces, Xcode object IDs and other
# legitimate 24-hex strings are everywhere in a repository).
ITEM_WORDS = re.compile(
    r"(?<![0-9A-Za-z])(?:answer|gold|question|hle|humanity|benchmark|item_?id|exams?(?![0-9A-Za-z]))",
    re.IGNORECASE,
)
COMMIT_CUE = re.compile(r"(?:commit |sha |@|/commit/|merge )$", re.IGNORECASE)

SKIP_SUFFIXES = {
    ".png", ".jpg", ".jpeg", ".gif", ".pdf", ".ico", ".woff", ".woff2", ".zip",
    ".gz", ".bin", ".wasm", ".rlib", ".parquet", ".onnx", ".safetensors",
}
# The guard, its hash list and its own tests (which build hostile fixtures
# on purpose) are exempt from scanning themselves.
# Exact repository paths (never basenames).
SELF_FILES = {
    "code/scripts/benchmark_content_guard.py",
    "code/scripts/benchmark_banned_shingles.txt",
    "code/scripts/tests/test_benchmark_content_guard.py",
}
SCOPE_INPUTS = SELF_FILES | {
    "code/scripts/benchmark_guard_allowlist.txt",
    "code/scripts/portfolio_checks.d/benchmark-content-guard.json",
    "code/specs/data/BENCHMARK-CONTENT-POLICY.md",
}

_WORD = re.compile(r"[a-z0-9]+")


_ESCAPES = re.compile(r"\\[nrt]")


def words(text: str) -> list[str]:
    # JSON/JS string escapes (a literal backslash-n between words) must not
    # become a stray "n" token, or escaped copies would evade the guard.
    return _WORD.findall(_ESCAPES.sub(" ", text).lower())


def sampled_shingles(text: str) -> set[str]:
    """Sampled 8-word shingle hashes (hex) of ``text``."""
    ws = words(text)
    out: set[str] = set()
    for i in range(len(ws) - SHINGLE_WORDS + 1):
        digest = hashlib.sha256(" ".join(ws[i : i + SHINGLE_WORDS]).encode()).digest()[:8]
        if int.from_bytes(digest, "big") % SAMPLE_MOD == 0:
            out.add(digest.hex())
    return out


def generate(items: list[dict]) -> str:
    lines = ["# <item-id> <sampled shingle hash>; generated by --generate, no item text."]
    for it in items:
        for h in sorted(sampled_shingles(it["text"])):
            lines.append(f"{it['id']} {h}")
    return "\n".join(lines) + "\n"


def load_banned(path: Path = HASH_FILE) -> dict[str, set[str]]:
    """Map shingle hash -> set of item ids."""
    banned: dict[str, set[str]] = defaultdict(set)
    if not path.is_file():
        raise SystemExit(f"benchmark guard: missing hash file {path}")
    for line in path.read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        item_id, h = line.split()
        banned[h].add(item_id)
    return banned


def _mixed(tok: str) -> bool:
    return any(c.isdigit() for c in tok) and any(c.isalpha() for c in tok)


def item_id_count(text: str, scoped: bool) -> int:
    """Count item-ID tokens.  Linear: one regex pass over the text.

    Scoped (benchmark data directory): every 24-hex ObjectId and every 10-23 hex
    ObjectId-prefixed run.  Elsewhere: a 24-hex token only on a line that also
    contains an ITEM_WORDS word.
    """
    n = 0
    line_end = -1  # cache: the item-word verdict for the line holding the last token
    line_has_word = False
    for m in OID24_RE.finditer(text):
        if not _mixed(m.group(0)):
            continue
        if scoped:
            n += 1
            continue
        if m.start() > line_end:  # first token of a new line: compute the verdict once
            start = text.rfind("\n", 0, m.start()) + 1
            end = text.find("\n", m.end())
            line_end = len(text) if end < 0 else end
            line_has_word = bool(ITEM_WORDS.search(text, start, line_end))
        if line_has_word:
            n += 1
    if scoped:
        for m in SCOPED_ID_RE.finditer(text):
            tok = m.group(0)
            if len(tok) == 24 or not _mixed(tok):
                continue  # 24-hex already counted above
            if len(tok) == 10 and COMMIT_CUE.search(text[max(0, m.start() - 8):m.start()]):
                continue
            n += 1
    return n


def scan_text(text: str, banned: dict[str, set[str]], path: str | None = None,
              allow_ids: bool = False) -> list[str]:
    """Return reasons (never item text) why ``text`` is banned; [] when clean.

    ``path`` (posix) enables the path-scoped 10-23 hex check; ``allow_ids`` is
    set only from the central allowlist, never from file content.
    """
    reasons: list[str] = []
    if not allow_ids:
        n = item_id_count(text, bool(path and BENCHMARK_DATA_DIR.search(path)))
        if n:
            reasons.append(f"{n} item-ID reference(s) (use a hash or a letter)")
    for marker in HLE_MARKERS:
        if marker in text:
            reasons.append("dataset canary marker present")
    if ITEM_SHAPE.search(text):
        reasons.append("raw HLE-style item record (id/question/answer/category)")
    hits: dict[str, set[str]] = defaultdict(set)
    for h in sampled_shingles(text):
        for item_id in banned.get(h, ()):
            hits[item_id].add(h)
    for item_id, hs in sorted(hits.items()):
        if len(hs) >= MIN_SHINGLE_HITS:
            reasons.append(f"item text of {item_id} ({len(hs)} shingles)")
    return reasons


def candidate_files(root: Path | None) -> list[Path]:
    if root is not None:
        return [p for p in root.rglob("*") if p.is_file()]
    repo = HERE.parent.parent
    res = subprocess.run(
        ["git", "-C", str(repo), "ls-files", "-z", "--", "code"],
        capture_output=True, check=True,
    )
    return [
        repo / os.fsdecode(name) for name in res.stdout.split(b"\0")
        if name and (repo / os.fsdecode(name)).is_file()
    ]


def changed_repository_files(base: str, repo: Path = REPO) -> list[Path] | None:
    """Find incremental inputs, or request a full scan when scope is uncertain."""
    if not re.fullmatch(r"[0-9a-f]{40}", base):
        return None
    git = ["git", "-C", str(repo)]
    if subprocess.run(
        [*git, "merge-base", "--is-ancestor", base, "HEAD"], check=False
    ).returncode:
        return None
    diff = subprocess.run(
        [*git, "diff", "--name-only", "-z", "--no-ext-diff", "--no-textconv",
         "--no-renames", base, "HEAD", "--"],
        capture_output=True,
        check=False,
    )
    if diff.returncode or (diff.stdout and not diff.stdout.endswith(b"\0")):
        return None
    paths = [Path(os.fsdecode(path)) for path in diff.stdout.split(b"\0") if path]
    # Changing a filter or a policy input can affect unchanged files.
    if any(path.name == ".gitattributes" or path.as_posix() in SCOPE_INPUTS for path in paths):
        return None

    # The full working-tree scan follows symlinks to files. A changed target
    # outside code/ could affect such a path without changing the link itself.
    entries = subprocess.run(
        [*git, "ls-files", "--stage", "-z", "--", "code/"],
        capture_output=True,
        check=False,
    )
    if entries.returncode or any(
        entry.startswith(b"120000 ") for entry in entries.stdout.split(b"\0")
    ):
        return None
    return [
        repo / path for path in paths
        if path.parts[0] == "code" and (repo / path).is_file()
    ]


def check_paths(paths: list[Path]) -> list[str]:
    problems = []
    for p in paths:
        posix = p.as_posix()
        if any(pat.search(posix) for pat in FORBIDDEN_PATH_PATTERNS):
            problems.append(f"{posix}: forbidden path (removed benchmark content)")
    return problems


def load_allowlist(path: Path = ALLOWLIST_FILE, repo: Path = REPO) -> tuple[set[str], list[str]]:
    """Exact repo paths exempt from the item-ID check; errors for bad entries."""
    allowed: set[str] = set()
    errors: list[str] = []
    if not path.is_file():
        return allowed, errors
    for n, line in enumerate(path.read_text().splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        entry, sep, reason = line.partition(" :: ")
        entry = entry.strip()
        if not sep or not reason.strip():
            errors.append(f"allowlist line {n}: need '<path> :: <reason>'")
        elif not (repo / entry).is_file():
            errors.append(f"allowlist line {n}: no such file {entry}")
        else:
            allowed.add(entry)
    return allowed, errors


def rel_path(p: Path, root: Path | None) -> str:
    try:
        return p.relative_to(root if root is not None else REPO).as_posix()
    except ValueError:
        return p.as_posix()


def scan(root: Path | None, banned: dict[str, set[str]],
         allowlist: set[str] | None = None) -> list[str]:
    return scan_files(candidate_files(root), root, banned, allowlist)


def scan_files(files: list[Path], root: Path | None, banned: dict[str, set[str]],
               allowlist: set[str] | None = None) -> list[str]:
    """Apply the full content policy to an already selected set of files."""
    allowed = allowlist or set()
    problems = check_paths(files)
    for p in files:
        rel = rel_path(p, root)
        if rel in SELF_FILES or p.suffix.lower() in SKIP_SUFFIXES:
            continue
        try:
            if p.stat().st_size > MAX_FILE_BYTES:
                problems.append(f"{rel}: over {MAX_FILE_BYTES} bytes, not scanned (fails closed)")
                continue
            text = p.read_bytes().decode("utf-8", errors="replace")
        except OSError as e:
            problems.append(f"{rel}: unreadable ({e.__class__.__name__}), not scanned (fails closed)")
            continue
        for reason in scan_text(text, banned, p.as_posix(), allow_ids=rel in allowed):
            problems.append(f"{rel}: {reason}")
    return problems


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", type=Path, help="scan all files under this directory")
    ap.add_argument("--generate", type=Path, metavar="ITEMS.json")
    args = ap.parse_args(argv)
    if args.generate:
        import json

        sys.stdout.write(generate(json.loads(args.generate.read_text())))
        return 0
    allowed, errors = load_allowlist()
    banned = load_banned()
    paths = None
    if args.root is None and (base := os.environ.get("BENCHMARK_CONTENT_DIFF_BASE")):
        paths = changed_repository_files(base)
    if paths is None:
        problems = errors + scan(args.root, banned, allowed)
    else:
        print(f"benchmark_content_guard: scanning {len(paths)} changed file(s)")
        problems = errors + scan_files(paths, None, banned, allowed)
    if problems:
        print("benchmark_content_guard: unpublishable benchmark content found:")
        for line in problems:
            print("  " + line)
        print("See code/specs/data/BENCHMARK-CONTENT-POLICY.md "
              "(commit IDs/hashes/measurements, never item text).")
        return 1
    print("benchmark_content_guard: clean")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
