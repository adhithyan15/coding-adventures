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
* ITEM_ID_REFS: official item IDs (24-hex ObjectIds, or 10+ hex prefixes of them)
  used as item references inside benchmark data directories (``adj<N>*``,
  ``e2-*``, ``*hle*`` under ``data/``).  An ID next to a gold value or a result
  row identifies exactly which item a finding is about, so it is treated as
  item-level content: reference items by a one-way hash or a letter instead.
  A file that legitimately needs hex strings of this shape (for example a
  fixture of hashes) may opt out with the marker ``benchmark-guard: allow-ids``
  anywhere in its text.  Commit hashes are skipped (a line that mentions a
  commit, sha, merge, PR or git).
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

# Benchmark data directories: where item IDs are item-level content.  Other
# code (hash tests, fixtures, protocol specs) legitimately contains 24-hex
# strings, so the ID check never runs there.
BENCHMARK_DATA_DIR = re.compile(r"(?:^|/)data/(?:adj\d[^/]*|e2-[^/]*|[^/]*hle[^/]*)/")
ALLOW_IDS_MARKER = "benchmark-guard: allow-ids"

# An ObjectId timestamp prefix: 6[2-9a-b] covers 2022-2027.  At least one digit
# and one letter keeps plain numbers and English words out.
_OID = r"6[2-9ab][0-9a-f]{8}(?:[0-9a-f]{14})?"
_HEX_BOUND = rf"(?<![0-9A-Za-z_]){_OID}(?![0-9A-Za-z_])"
ITEM_ID_RE = re.compile(_HEX_BOUND)
# 10-hex prefixes only count in an item context (a JSON key, or a line that
# talks about items / gold / answers); 24-hex ObjectIds count anywhere.
ITEM_CONTEXT = re.compile(
    r"item|hle|gold|answer|question|solution|\bid\b|qid|oracle|result", re.IGNORECASE)
COMMIT_CONTEXT = re.compile(r"commit|\bsha|merge|\bPR\b|\bgit\b|pull/|checkout|revert", re.IGNORECASE)
JSON_KEY_ID = re.compile(r'"' + _OID + r'"\s*:')

SKIP_SUFFIXES = {
    ".png", ".jpg", ".jpeg", ".gif", ".pdf", ".ico", ".woff", ".woff2", ".zip",
    ".gz", ".bin", ".wasm", ".rlib", ".parquet", ".onnx", ".safetensors",
}
# The guard, its hash list and its own tests (which build hostile fixtures
# on purpose) are exempt from scanning themselves.
SELF_FILES = {
    "benchmark_content_guard.py",
    "benchmark_banned_shingles.txt",
    "test_benchmark_content_guard.py",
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


def item_id_lines(text: str) -> int:
    """Count lines that reference an HLE-style item ID (see ITEM_ID_REFS)."""
    n = 0
    for line in text.splitlines():
        if COMMIT_CONTEXT.search(line):
            continue
        for m in ITEM_ID_RE.finditer(line):
            tok = m.group(0)
            if not (any(c.isdigit() for c in tok) and any(c.isalpha() for c in tok)):
                continue
            if len(tok) == 24 or JSON_KEY_ID.search(line) or ITEM_CONTEXT.search(line):
                n += 1
                break
    return n


def scan_text(text: str, banned: dict[str, set[str]], path: str | None = None) -> list[str]:
    """Return reasons (never item text) why ``text`` is banned; [] when clean.

    ``path`` (posix) enables the path-scoped item-ID check.
    """
    reasons: list[str] = []
    if (path is not None and BENCHMARK_DATA_DIR.search(path)
            and ALLOW_IDS_MARKER not in text):
        n = item_id_lines(text)
        if n:
            reasons.append(f"{n} line(s) reference benchmark item IDs (use a hash or a letter)")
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
        ["git", "-C", str(repo), "ls-files", "code"],
        capture_output=True, text=True, check=True,
    )
    return [repo / line for line in res.stdout.splitlines() if (repo / line).is_file()]


def check_paths(paths: list[Path]) -> list[str]:
    problems = []
    for p in paths:
        posix = p.as_posix()
        if any(pat.search(posix) for pat in FORBIDDEN_PATH_PATTERNS):
            problems.append(f"{posix}: forbidden path (removed benchmark content)")
    return problems


def scan(root: Path | None, banned: dict[str, set[str]]) -> list[str]:
    files = candidate_files(root)
    problems = check_paths(files)
    for p in files:
        if p.name in SELF_FILES or p.suffix.lower() in SKIP_SUFFIXES:
            continue
        try:
            if p.stat().st_size > MAX_FILE_BYTES:
                continue
            text = p.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        for reason in scan_text(text, banned, p.as_posix()):
            problems.append(f"{p.as_posix()}: {reason}")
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
    problems = scan(args.root, load_banned())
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
