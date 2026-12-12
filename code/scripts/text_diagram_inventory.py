#!/usr/bin/env python3
"""Inventory text diagrams without rewriting or classifying examples as diagrams blindly.

The scanner reads every tracked, UTF-8 text file. It records Mermaid fences and
high-signal ASCII/Unicode drawings in Markdown or source comments. Code fences,
tables and terminal transcripts remain explicit exclusions unless they contain
strong diagram structure. Candidate review/conversion decisions live in a
separate JSON manifest so the generated inventory stays reproducible.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
from collections import Counter
from pathlib import Path
from typing import Any

VERSION = 1
MAX_FILE_BYTES = 1_000_000
FENCE = re.compile(r"^\s*(`{3,}|~{3,})([^`]*)$")
MERMAID = re.compile(r"^\s*(`{3,}|~{3,})\s*mermaid\s*$", re.IGNORECASE)
COMMENT_PREFIX = re.compile(r"^\s*(?://+|#+|\*+|--+|%+|;+|//!|///)\s?")
ARROW_RE = re.compile(r"(?:--?>|<--?|[↔↕↖↗↘↙←→↑↓⇐⇒⇑⇓➜➝➞])")
TRANSCRIPT = re.compile(r"^\s*(?:[$#]\s+|λ\s*>|PS\s*>|>>>?\s+|\.\.\.\s+)")
TABLE_SEPARATOR = re.compile(r"^\s*(?:\|?\s*:?-{3,}:?\s*\|)+\s*$")


def sha256(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def tracked_files(root: Path) -> list[str]:
    output = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z"],
        check=True,
        capture_output=True,
    ).stdout
    return sorted(part.decode("utf-8", "surrogateescape") for part in output.split(b"\0") if part)


def is_markdown(path: str) -> bool:
    return Path(path).suffix.lower() in {".md", ".markdown", ".mdown", ".mdx"}


def is_comment_file(path: str) -> bool:
    return Path(path).suffix.lower() in {
        ".c", ".cc", ".cpp", ".cs", ".css", ".dart", ".ex", ".exs", ".go",
        ".h", ".hpp", ".java", ".js", ".jsx", ".kt", ".lua", ".m", ".mm",
        ".php", ".pl", ".py", ".rb", ".rs", ".scala", ".sh", ".sql", ".swift",
        ".toml", ".ts", ".tsx", ".yaml", ".yml",
    }


def normalise_comment(line: str) -> str | None:
    match = COMMENT_PREFIX.match(line)
    return line[match.end() :] if match else None


def diagram_signal(lines: list[str]) -> tuple[str | None, str | None]:
    """Return (format, exclusion reason) for a short contiguous block."""
    visible = [line for line in lines if line.strip()]
    if len(visible) < 2:
        return None, None
    if sum(bool(TRANSCRIPT.match(line)) for line in visible) >= max(1, len(visible) // 2):
        return None, "terminal_transcript"
    if all("|" in line for line in visible) and any(TABLE_SEPARATOR.match(line) for line in visible):
        return None, "markdown_or_ascii_table"
    chars = "".join(visible)
    has_arrow = any(ARROW_RE.search(line) for line in visible)
    unicode_box_lines = sum(any(char in "┌┐└┘├┤┬┴┼─━═║│╔╗╚╝╠╣╦╩╬╭╮╰╯╴╶╸╺" for char in line) for line in visible)
    ascii_box_lines = sum(
        line.count("+") >= 2 or line.count("|") >= 2 or bool(re.search(r"\+[-=]{2,}\+", line))
        for line in visible
    )
    if has_arrow and (unicode_box_lines >= 2 or ascii_box_lines >= 2):
        return ("unicode" if any(ord(char) > 127 for char in chars) else "ascii"), None
    if unicode_box_lines >= 3:
        return "unicode", None
    if ascii_box_lines >= 3 and has_arrow:
        return "ascii", None
    return None, None


def candidate(path: str, start: int, end: int, context: str, kind: str, source: str) -> dict[str, Any]:
    return {
        "path": path,
        "lineStart": start,
        "lineEnd": end,
        "context": context,
        "kind": kind,
        "sourceSha256": sha256(source),
        "review": "needs_review",
    }


def scan_markdown(path: str, text: str) -> tuple[list[dict[str, Any]], Counter[str]]:
    lines = text.splitlines()
    results: list[dict[str, Any]] = []
    excluded: Counter[str] = Counter()
    i = 0
    while i < len(lines):
        opening = MERMAID.match(lines[i])
        fence = FENCE.match(lines[i])
        if fence:
            marker = fence.group(1)
            content: list[str] = []
            j = i + 1
            while j < len(lines) and not re.match(rf"^\s*{re.escape(marker[0])}{{{len(marker)},}}\s*$", lines[j]):
                content.append(lines[j])
                j += 1
            source = "\n".join(content) + ("\n" if content else "")
            if opening:
                results.append(candidate(path, i + 1, j, "markdown_fence", "mermaid", source))
            else:
                kind, reason = diagram_signal(content)
                if kind:
                    results.append(candidate(path, i + 1, j, "fenced_text_drawing", kind, source))
                else:
                    excluded["code_or_transcript_fence"] += 1
            i = min(j + 1, len(lines))
            continue

        if lines[i].strip().startswith("|"):
            block = [lines[i]]
            j = i + 1
            while j < len(lines) and lines[j].strip().startswith("|"):
                block.append(lines[j])
                j += 1
            if len(block) > 1:
                excluded["markdown_table"] += 1
            i = j
            continue

        block = [lines[i]]
        j = i + 1
        while j < len(lines) and lines[j].strip() and not FENCE.match(lines[j]) and not lines[j].lstrip().startswith("|"):
            block.append(lines[j])
            j += 1
        kind, reason = diagram_signal(block)
        if kind:
            results.append(candidate(path, i + 1, j, "markdown_text", kind, "\n".join(block)))
        elif reason:
            excluded[reason] += 1
        i = j
    return results, excluded


def scan_comments(path: str, text: str) -> tuple[list[dict[str, Any]], Counter[str]]:
    lines = text.splitlines()
    results: list[dict[str, Any]] = []
    excluded: Counter[str] = Counter()
    block: list[str] = []
    starts: list[int] = []

    def flush() -> None:
        if not block:
            return
        kind, reason = diagram_signal(block)
        if kind:
            source = "\n".join(block)
            results.append(candidate(path, starts[0], starts[-1], "source_comment", kind, source))
        elif reason:
            excluded[f"comment_{reason}"] += 1
        block.clear()
        starts.clear()

    for number, line in enumerate(lines, 1):
        content = normalise_comment(line)
        if content is None:
            flush()
        elif content.strip():
            block.append(content)
            starts.append(number)
        else:
            flush()
    flush()
    return results, excluded


def load_reviews(path: Path | None) -> tuple[set[tuple[str, str]], set[tuple[str, str]], dict[tuple[str, str], str]]:
    if path is None or not path.exists():
        return set(), set(), {}
    data = json.loads(path.read_text(encoding="utf-8"))
    converted = {(entry["path"], entry["sourceSha256"]) for entry in data.get("converted", [])}
    upgraded = {(entry["path"], entry["sourceSha256"]) for entry in data.get("upgradedExisting", [])}
    exclusions = {
        (entry["path"], entry["sourceSha256"]): entry["reason"]
        for entry in data.get("excluded", [])
    }
    return converted, upgraded, exclusions


def build_inventory(root: Path, reviews: Path | None = None) -> dict[str, Any]:
    candidates: list[dict[str, Any]] = []
    excluded: Counter[str] = Counter()
    scanned = 0
    skipped = Counter()
    for relative in tracked_files(root):
        file = root / relative
        try:
            raw = file.read_bytes()
        except OSError:
            skipped["unreadable"] += 1
            continue
        if len(raw) > MAX_FILE_BYTES or b"\0" in raw:
            skipped["binary_or_over_limit"] += 1
            continue
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            skipped["non_utf8"] += 1
            continue
        scanned += 1
        if is_markdown(relative):
            found, omitted = scan_markdown(relative, text)
        elif is_comment_file(relative):
            found, omitted = scan_comments(relative, text)
        else:
            continue
        candidates.extend(found)
        excluded.update(omitted)

    converted, upgraded, explicit_exclusions = load_reviews(reviews)
    for item in candidates:
        key = (item["path"], item["sourceSha256"])
        if key in converted:
            item["review"] = "converted"
        elif key in upgraded:
            item["review"] = "upgraded_existing_renderer"
        elif key in explicit_exclusions:
            item["review"] = "explicit_exclusion"
            item["exclusionReason"] = explicit_exclusions[key]
        else:
            item["review"] = "needs_review"
    counts = Counter(item["review"] for item in candidates)
    by_kind = Counter(item["kind"] for item in candidates)
    return {
        "inventoryVersion": VERSION,
        "scope": "all tracked UTF-8 text files up to 1MB; Markdown blocks and source-language comments",
        "interpretation": "Candidates are scanner hits for human triage, not a verified diagram count or a completion metric. Each identity is the exact (path, sourceSha256, line range) occurrence.",
        "reviewStatus": {
            "needs_review": "candidate not yet classified or converted",
            "converted": "source occurrence has a rendered consumer recorded in the review manifest",
            "upgraded_existing_renderer": "previously rendered source occurrence now has a reviewed semantic diagram renderer; the source text was not converted in this work",
            "explicit_exclusion": "reviewed occurrence intentionally remains text with a stated reason",
        },
        "knownLimits": [
            "Only Markdown blocks and comments in the listed source extensions are scanned; inline prose drawings and other languages may be missed.",
            "High-signal box-and-arrow heuristics can still include false positives; candidate rows must be reviewed before conversion.",
            "Code and fenced text examples, terminal transcripts, and tables are exclusion counts, not diagram classification decisions.",
        ],
        "scanner": "code/scripts/text_diagram_inventory.py",
        "filesScanned": scanned,
        "skippedFiles": dict(sorted(skipped.items())),
        "candidateCount": len(candidates),
        "candidateKinds": dict(sorted(by_kind.items())),
        "reviewCounts": dict(sorted(counts.items())),
        "excludedBlocks": dict(sorted(excluded.items())),
        "reviewManifest": str(reviews.relative_to(root)) if reviews else None,
        "candidates": candidates,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--reviews", type=Path, help="review manifest with explicit conversions/exclusions")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--check", action="store_true", help="compare generated bytes with --output")
    args = parser.parse_args()
    root = args.root.resolve()
    reviews = args.reviews.resolve() if args.reviews else None
    generated = (json.dumps(build_inventory(root, reviews), ensure_ascii=False, indent=2) + "\n").encode()
    if args.check:
        try:
            current = args.output.read_bytes()
        except OSError as error:
            print(f"missing inventory: {error}")
            return 1
        if current != generated:
            print(f"STALE: {args.output}")
            return 1
        print(f"OK: {args.output}")
        return 0
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(generated)
    report = json.loads(generated)
    print(
        f"wrote {args.output}: {report['candidateCount']} candidates; "
        f"{report['reviewCounts'].get('converted', 0)} converted; "
        f"{report['reviewCounts'].get('upgraded_existing_renderer', 0)} existing renderers upgraded; "
        f"{report['reviewCounts'].get('explicit_exclusion', 0)} explicit exclusions; "
        f"{report['reviewCounts'].get('needs_review', 0)} need review"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
