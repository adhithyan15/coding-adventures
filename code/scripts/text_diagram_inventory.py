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
import os
import re
import stat
import subprocess
from collections import Counter
from pathlib import Path, PurePosixPath
from typing import Any

VERSION = 2
MAX_FILE_BYTES = 1_000_000
MAX_TRACKED_PATHS = 500_000
MAX_TRACKED_PATH_BYTES = 64 * 1024 * 1024
MAX_TOTAL_READ_BYTES = 1_000_000_000
MAX_CANDIDATES = 100_000
SAFE_DESCRIPTOR_OPEN = (
    hasattr(os, "O_NOFOLLOW") and hasattr(os, "O_DIRECTORY")
    and os.open in os.supports_dir_fd and os.stat in os.supports_dir_fd
)
FENCE = re.compile(r"^\s*(`{3,}|~{3,})([^`]*)$")
MERMAID = re.compile(r"^\s*(`{3,}|~{3,})\s*mermaid\s*$", re.IGNORECASE)
COMMENT_PREFIX = re.compile(r"^\s*(?://+|#+|\*+|--+|%+|;+|//!|///)\s?")
UNICODE_ARROW_RE = re.compile(r"[↔↕↖↗↘↙←→↑↓⇐⇒⇑⇓➜➝➞]")


def has_arrow_token(line: str) -> bool:
    return "->" in line or "<-" in line or bool(UNICODE_ARROW_RE.search(line))
TRANSCRIPT = re.compile(r"^\s*(?:[$#]\s+|λ\s*>|PS\s*>|>>>?\s+|\.\.\.\s+)")
TABLE_SEPARATOR = re.compile(r"^\s*(?:\|?\s*:?-{3,}:?\s*\|)+\s*$")


def sha256(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def tracked_files(root: Path) -> tuple[list[str], str | None]:
    """Enumerate tracked paths with finite output-byte and entry budgets."""
    process = subprocess.Popen(
        ["git", "-C", str(root), "ls-files", "-z"],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    assert process.stdout is not None
    files: list[str] = []
    pending = b""
    total_bytes = 0
    reason: str | None = None
    while True:
        chunk = process.stdout.read(64 * 1024)
        if not chunk:
            break
        total_bytes += len(chunk)
        if total_bytes > MAX_TRACKED_PATH_BYTES:
            reason = "tracked_path_byte_budget"
            break
        parts = (pending + chunk).split(b"\0")
        pending = parts.pop()
        for part in parts:
            if not part:
                continue
            files.append(part.decode("utf-8", "surrogateescape"))
            if len(files) > MAX_TRACKED_PATHS:
                reason = "tracked_path_count_budget"
                break
        if reason is not None:
            break
    if reason is not None:
        process.kill()
    process.stdout.close()
    process.wait()
    if reason is None and process.returncode != 0:
        reason = "git_enumeration_failed"
    if reason is None and pending:
        files.append(pending.decode("utf-8", "surrogateescape"))
        if len(files) > MAX_TRACKED_PATHS:
            reason = "tracked_path_count_budget"
    return sorted(files), reason


def is_markdown(path: str) -> bool:
    return Path(path).suffix.lower() in {".md", ".markdown", ".mdown", ".mdx"}


def is_comment_file(path: str) -> bool:
    return Path(path).suffix.lower() in {
        ".c", ".cc", ".cpp", ".cs", ".css", ".dart", ".ex", ".exs", ".go",
        ".h", ".hpp", ".java", ".js", ".jsx", ".kt", ".lua", ".m", ".mm",
        ".php", ".pl", ".py", ".rb", ".rs", ".scala", ".sh", ".sql", ".swift",
        ".toml", ".ts", ".tsx", ".yaml", ".yml",
    }


def is_scannable(path: str) -> bool:
    return is_markdown(path) or is_comment_file(path)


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
    has_arrow = any(has_arrow_token(line) for line in visible)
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


def read_tracked_file(
    root_fd: int,
    relative: str,
    max_bytes: int = MAX_FILE_BYTES + 1,
) -> tuple[bytes | None, str | None, int]:
    """Read at most MAX_FILE_BYTES+1 from a tracked regular file without following links."""
    if not SAFE_DESCRIPTOR_OPEN:
        return None, "safe_open_unsupported", 0
    parts = PurePosixPath(relative).parts
    if not parts or relative.startswith("/") or any(part in {"", ".", ".."} for part in parts):
        return None, "unsafe_path", 0

    parent_fd = root_fd
    opened_dirs: list[int] = []
    try:
        for component in parts[:-1]:
            try:
                metadata = os.stat(component, dir_fd=parent_fd, follow_symlinks=False)
            except OSError:
                return None, "unreadable", 0
            if stat.S_ISLNK(metadata.st_mode):
                return None, "symlink", 0
            if not stat.S_ISDIR(metadata.st_mode):
                return None, "non_regular_path_component", 0
            try:
                child_fd = os.open(
                    component,
                    os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW,
                    dir_fd=parent_fd,
                )
            except OSError:
                return None, "unsafe_or_unreadable_path_component", 0
            opened_dirs.append(child_fd)
            parent_fd = child_fd

        leaf = parts[-1]
        try:
            before = os.stat(leaf, dir_fd=parent_fd, follow_symlinks=False)
        except OSError:
            return None, "unreadable", 0
        if stat.S_ISLNK(before.st_mode):
            return None, "symlink", 0
        if not stat.S_ISREG(before.st_mode):
            return None, "non_regular", 0
        if before.st_size > MAX_FILE_BYTES:
            return None, "over_limit", 0
        if before.st_size > max_bytes:
            return None, "total_read_budget", 0

        try:
            file_fd = os.open(
                leaf,
                os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK,
                dir_fd=parent_fd,
            )
        except OSError:
            return None, "unsafe_or_unreadable_file", 0
        try:
            after = os.fstat(file_fd)
            if not stat.S_ISREG(after.st_mode):
                return None, "non_regular", 0
            if (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino):
                return None, "changed_during_open", 0
            if after.st_size > MAX_FILE_BYTES:
                return None, "over_limit", 0
            if after.st_size > max_bytes:
                return None, "total_read_budget", 0
            chunks: list[bytes] = []
            total = 0
            cap = min(MAX_FILE_BYTES + 1, max_bytes)
            while total < cap:
                chunk = os.read(file_fd, min(64 * 1024, cap - total))
                if not chunk:
                    break
                chunks.append(chunk)
                total += len(chunk)
            if total > MAX_FILE_BYTES:
                return None, "over_limit", total
            after_read = os.fstat(file_fd)
            if (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns) != (
                after_read.st_dev, after_read.st_ino, after_read.st_size, after_read.st_mtime_ns
            ):
                return None, "changed_during_read", total
            if total < after_read.st_size:
                return None, "total_read_budget", total
            return b"".join(chunks), None, total
        finally:
            os.close(file_fd)
    finally:
        for directory_fd in reversed(opened_dirs):
            os.close(directory_fd)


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
    total_read = 0
    candidate_limit_hit = False
    root_path_count, enumeration_reason = 0, None
    files, enumeration_reason = tracked_files(root)
    root_path_count = len(files)
    scannable_path_count = sum(1 for path in files if is_scannable(path))
    if enumeration_reason is not None:
        skipped[enumeration_reason] += 1
    root_fd: int | None = None
    if not SAFE_DESCRIPTOR_OPEN:
        skipped["safe_open_unsupported"] += scannable_path_count
    else:
        root_fd = os.open(root.resolve(), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        if root_fd is None:
            files_to_scan: list[str] = []
        else:
            files_to_scan = files
        for relative in files_to_scan:
            try:
                relative.encode("utf-8")
            except UnicodeEncodeError:
                skipped["non_utf8_path"] += 1
                continue
            if not is_scannable(relative):
                continue
            remaining = MAX_TOTAL_READ_BYTES - total_read
            if remaining <= 0:
                skipped["total_read_budget"] += 1
                break
            raw, reason, consumed = read_tracked_file(root_fd, relative, remaining)
            total_read += consumed
            if reason is not None:
                skipped[reason] += 1
                continue
            assert raw is not None
            if b"\0" in raw:
                skipped["binary"] += 1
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
            if len(candidates) + len(found) > MAX_CANDIDATES:
                candidates.extend(found[: MAX_CANDIDATES - len(candidates)])
                skipped["candidate_count_budget"] += 1
                candidate_limit_hit = True
                break
            candidates.extend(found)
            excluded.update(omitted)
    finally:
        if root_fd is not None:
            os.close(root_fd)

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
        "scope": "eligible tracked regular, non-symlink UTF-8 files up to 1MB; Markdown blocks and source-language comments",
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
            "Tracked paths that are not valid UTF-8 are skipped before file access because the JSON artifact uses UTF-8 paths.",
            "Symlinks, non-regular files, over-limit files, binary files, unsupported-safe-open platforms and read races are skipped and counted.",
        ],
        "scanner": "code/scripts/text_diagram_inventory.py",
        "filesScanned": scanned,
        "trackedPathsEnumerated": root_path_count,
        "scannablePathsEnumerated": scannable_path_count,
        "outOfScopePaths": root_path_count - scannable_path_count,
        "bytesRead": total_read,
        "scanBudgets": {
            "maxTrackedPaths": MAX_TRACKED_PATHS,
            "maxTrackedPathBytes": MAX_TRACKED_PATH_BYTES,
            "maxBytesRead": MAX_TOTAL_READ_BYTES,
            "maxFileBytes": MAX_FILE_BYTES,
            "maxCandidates": MAX_CANDIDATES,
        },
        "coverageComplete": not any(
            key in skipped
            for key in {
                "git_enumeration_failed", "tracked_path_byte_budget", "tracked_path_count_budget", "total_read_budget",
                "candidate_count_budget", "symlink", "non_regular", "non_regular_path_component",
                "non_utf8_path", "unsafe_path", "safe_open_unsupported", "unreadable", "unsafe_or_unreadable_file",
                "unsafe_or_unreadable_path_component", "changed_during_open", "changed_during_read",
                "over_limit", "binary", "non_utf8",
            }
        ) and not candidate_limit_hit,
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
