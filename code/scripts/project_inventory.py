"""Inventory project and grammar surfaces from one Git revision."""

import argparse
import json
import re
import subprocess
from collections import Counter, defaultdict
from pathlib import Path
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
PAGES = "https://adhithyan15.github.io/coding-adventures/"
OTHER_DEPLOY_DESTINATIONS = {
    "deploy-blog.yml": "blog/",
    "deploy-root.yml": "",
    "human-languages-books.yml": "human-languages/books/",
}


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", "-C", str(ROOT), *args])


def git_tree(revision: str) -> list[str]:
    return [
        path.decode()
        for path in git(
            "ls-tree", "-r", "-z", "--name-only", revision, "--", "code", ".github"
        ).split(b"\0")
        if path
    ]


def relative_files(paths: list[str], subtree: str, levels: int) -> dict[str, list[str]]:
    """Group tracked files at a fixed depth, without guessing package equivalence."""
    groups: dict[str, list[str]] = defaultdict(list)
    for path in paths:
        if path.startswith(subtree + "/"):
            pieces = path.removeprefix(subtree + "/").split("/")
            if len(pieces) > levels:
                groups["/".join(pieces[:levels])].append("/".join(pieces[levels:]))
    return dict(sorted(groups.items()))


def markdown_text(value: str) -> str:
    """Keep contributor-authored names on one line and render them as text."""
    line = "".join(char if char.isprintable() else " " for char in value)
    return re.sub(r"[&<>\[\]\\|*_`~!#.:@]", lambda match: f"&#{ord(match[0])};", line)


def link(label: str, path: str) -> str:
    return f"[{markdown_text(label)}]({quote(path, safe='/.-_')})"


def evidence(files: list[str]) -> str:
    """Describe tracked artifacts only. A test file is evidence to investigate."""
    tags = []
    if any(path.lower() in ("readme", "readme.md", "readme.rst") for path in files):
        tags.append("README")
    if any(
        path in ("BUILD", "BUILD_linux", "BUILD_mac", "BUILD_windows") for path in files
    ):
        tags.append("BUILD")
    if any(
        {"test", "tests", "spec", "__tests__"}.intersection(path.split("/")[:-1])
        or re.search(r"(^|/)(test_|Test)|(_test|\.test|\.spec)\.[^/]+$", path)
        for path in files
    ):
        tags.append("test files")
    return ", ".join(tags) or "source files"


def append_programs(
    out: list[str], groups: dict[str, list[str]], *, title: str, subtree: str
) -> None:
    out.extend([f"## {title}", ""])
    ecosystems = sorted({key.split("/", 1)[0] for key in groups})
    for ecosystem in ecosystems:
        entries = {
            key: value
            for key, value in groups.items()
            if key.startswith(ecosystem + "/")
        }
        out.extend(
            [
                f"### {markdown_text(ecosystem)} ({len(entries)})",
                "",
                "| Directory | Tracked evidence |",
                "|---|---|",
            ]
        )
        for key, files in entries.items():
            name = key.split("/", 1)[1]
            out.append(
                f"| {link(name, f'../../{subtree}/{key}/')} | {evidence(files)} |"
            )
        out.append("")


def render(revision: str, paths: list[str], include_packages: bool) -> str:
    programs = relative_files(paths, "code/programs", 2)
    grammars = relative_files(paths, "code/grammars", 1)
    packages = relative_files(paths, "code/packages", 2)
    ecosystems = Counter(key.split("/", 1)[0] for key in packages)
    workflow_paths = sorted(
        path for path in paths if path.startswith(".github/workflows/")
    )
    languages = json.loads(
        git("show", f"{revision}:code/learning/human-languages/core/languages.json")
    )["languages"]

    out = [
        "# Tracked project and language inventory",
        "",
        f"Git revision `{revision}`.",
        "",
        (
            f"**{len(programs):,} program directories**, **{len(grammars):,} grammar families**, "
            f"**{len(packages):,} package directories** in {len(ecosystems)} ecosystems, and "
            f"**{len(languages)} human-language tracks**."
        ),
        "",
        (
            "The inventory counts tracked directories. A program may have sibling ports. "
            "A grammar family can be a data format, hardware language, or document schema. "
            "Tracked evidence and deployment recipes are discovery signals. "
            "Readiness requires a separate verification result."
        ),
        "",
        "## Declared Pages destinations",
        "",
        "| Site | Deployment source |",
        "|---|---|",
    ]
    for path in workflow_paths:
        name = path.rsplit("/", 1)[-1]
        if name not in OTHER_DEPLOY_DESTINATIONS and not name.startswith("deploy-"):
            continue
        destination = OTHER_DEPLOY_DESTINATIONS.get(name)
        if destination is None:
            source = git("show", f"{revision}:{path}").decode()
            match = re.search(
                r"^ +destination_dir: ([A-Za-z0-9_/-]+)\s*$", source, re.MULTILINE
            )
            if match is None:
                out.append(f"| Inspect workflow | {link(name, '../../../' + path)} |")
                continue
            destination = match[1].rstrip("/") + "/"
        out.append(
            f"| [{destination or 'root'}]({PAGES}{destination}) "
            f"| {link(name, '../../../' + path)} |"
        )
    out.extend(["", "## Release workflow inventory", ""])
    out.extend(
        f"- {link(path.rsplit('/', 1)[-1], '../../../' + path)}"
        for path in workflow_paths
        if path.rsplit("/", 1)[-1].startswith("release-")
    )
    out.extend(
        ["", "## Grammar families", "", "| Family | Tracked definitions |", "|---|---|"]
    )
    for name, files in grammars.items():
        definitions = sorted(
            {Path(path).suffix for path in files} & {".tokens", ".grammar"}
        )
        out.append(
            f"| {link(name, f'../../grammars/{name}/')} "
            f"| {', '.join(definitions) or 'support files'} |"
        )

    out.extend(
        [
            "",
            "## Human-language tracks",
            "",
            "| Track | Family | Status |",
            "|---|---|---|",
        ]
    )
    for lane in languages:
        cells = " | ".join(
            markdown_text(lane[key]) for key in ("name", "family", "status")
        )
        out.append(f"| {cells} |")
    out.extend(
        [
            "",
            "## Package coverage by implementation ecosystem",
            "",
            "| Ecosystem | Tracked package directories |",
            "|---|---:|",
        ]
    )
    for ecosystem, count in sorted(ecosystems.items()):
        out.append(f"| {link(ecosystem, f'../../packages/{ecosystem}/')} | {count:,} |")
    out.extend(["", "For a per-package inventory, pass `--include-packages`.", ""])
    append_programs(
        out, programs, title="Programs by implementation ecosystem", subtree="programs"
    )
    if include_packages:
        append_programs(
            out,
            packages,
            title="Packages by implementation ecosystem",
            subtree="packages",
        )
    return "\n".join(out).rstrip() + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision", nargs="?", default="HEAD")
    parser.add_argument("--include-packages", action="store_true")
    args = parser.parse_args()
    revision = git(
        "rev-parse", "--verify", "--end-of-options", args.revision + "^{commit}"
    )
    revision_text = revision.decode().strip()
    print(render(revision_text, git_tree(revision_text), args.include_packages), end="")


if __name__ == "__main__":
    main()
