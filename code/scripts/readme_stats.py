#!/usr/bin/env python3
"""Keep the evidence table in the root README equal to the generated stats JSON.

The root ``README.md`` carries a small table of repository numbers.  Those numbers
must never be typed by hand: they come from ``code/sites/data/portfolio-stats.json``
(written by ``portfolio_stats.py``).  This script is the other half of that
contract.

    python3 -I code/scripts/readme_stats.py --check   # fail if the README drifted
    python3 -I code/scripts/readme_stats.py --write   # rewrite the table in place

The table sits between two marker comments::

    <!-- readme-stats:begin -->
    ...
    <!-- readme-stats:end -->

``--check`` renders the table from the JSON and compares it with what is between
the markers, byte for byte.  It reads only the README and the JSON, so it works
in a sparse checkout.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
STATS_REL = "code/sites/data/portfolio-stats.json"
README_REL = "README.md"
BEGIN = "<!-- readme-stats:begin -->"
END = "<!-- readme-stats:end -->"


class ReadmeStatsError(Exception):
    """The README or the JSON cannot be used."""


def _count(doc: dict, key: str) -> int:
    try:
        value = doc["counts"][key]
    except (KeyError, TypeError) as exc:
        raise ReadmeStatsError(f"stats JSON has no counts.{key}") from exc
    if not isinstance(value, int) or isinstance(value, bool):
        raise ReadmeStatsError(f"counts.{key} is not an integer")
    return value


def render_table(doc: dict) -> str:
    """The table text (no markers), computed only from the stats document."""
    try:
        commit = doc["commit"]
        date = doc["commitDate"]
        commits = doc["commitsOnMain"]
        lanes = doc["hostLanguageLanes"]["count"]
    except (KeyError, TypeError) as exc:
        raise ReadmeStatsError(f"stats JSON is missing {exc}") from exc
    if not isinstance(commit, str) or len(commit) < 12:
        raise ReadmeStatsError("stats JSON has no valid commit")
    rows = [
        ("Commits on `main`", commits),
        ("Packages", _count(doc, "packages")),
        ("Host language lanes", lanes),
        ("Programs and apps", _count(doc, "programs")),
        ("Specifications", _count(doc, "specs")),
        ("Lesson files (one per recorded mistake)", _count(doc, "lessonShards")),
        ("Packages with a capability manifest", _count(doc, "requiredCapabilitiesFiles")),
        ("Grammar families", _count(doc, "grammarFamilies")),
    ]
    lines = ["| Measure | Count |", "|---|---:|"]
    lines += [f"| {label} | {value:,} |" for label, value in rows]
    lines.append("")
    lines.append(f"As of `{commit[:12]}` ({date}).")
    return "\n".join(lines)


def split_readme(text: str) -> tuple[str, str, str]:
    """Return (before, between, after) around the marker comments."""
    if text.count(BEGIN) != 1 or text.count(END) != 1:
        raise ReadmeStatsError(f"README needs exactly one {BEGIN} and one {END}")
    head, rest = text.split(BEGIN)
    body, tail = rest.split(END)
    return head, body, tail


def check(readme: str, doc: dict) -> str | None:
    """None when the README table equals the JSON, else a message."""
    _, body, _ = split_readme(readme)
    if body.strip("\n") != render_table(doc):
        return (
            "README evidence table differs from code/sites/data/portfolio-stats.json; "
            "run: python3 code/scripts/readme_stats.py --write"
        )
    return None


def rewrite(readme: str, doc: dict) -> str:
    head, _, tail = split_readme(readme)
    return f"{head}{BEGIN}\n{render_table(doc)}\n{END}{tail}"


def main(argv: list[str] | None = None, repo: Path = REPO_ROOT) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="fail if the README table drifted")
    mode.add_argument("--write", action="store_true", help="rewrite the README table")
    args = ap.parse_args(argv)
    try:
        doc = json.loads((repo / STATS_REL).read_text(encoding="utf-8"))
        readme_path = repo / README_REL
        readme = readme_path.read_text(encoding="utf-8")
        if args.check:
            problem = check(readme, doc)
            if problem:
                print(f"readme_stats: {problem}", file=sys.stderr)
                return 1
            print("readme_stats: ok")
            return 0
        readme_path.write_text(rewrite(readme, doc), encoding="utf-8")
        return 0
    except (OSError, ValueError, ReadmeStatsError) as exc:
        print(f"readme_stats: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
