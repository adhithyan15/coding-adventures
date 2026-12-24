"""Package-page data generator for the portfolio site (PF-020b, PF-020c).

Every directory ``code/packages/<lane>/<name>`` gets a landing page on the
products site, and none of that page is written by hand.  This script reads the
repository's own text and writes one JSON file, ``code/sites/data/portfolio-packages.json``,
that the site renders (``code/sites/products/render-packages.ts``).

The one rule: say only what the repository computes
===================================================

A page may show a floor check as ``met`` or ``not met`` only when this script
computed it from files.  Anything else is ``not computed yet``.  The same goes
for the claim-ladder rung: it is read from the package's ``assurance_report.json``
by *the release gate's own functions* (``code/scripts/release_gate.py``,
``claim_rung`` and ``weakest``), so the site cannot disagree with what the gate
would compute.  A package with no report is "not on the ladder yet"; this script
never implies a rung.

What it reads (git objects at one commit, nothing else)
=======================================================

``git ls-tree`` and ``git cat-file`` at the ``--as-of`` commit.  It never reads
the working tree, so a sparse checkout and a full checkout agree, and the same
commit always produces the same bytes (no clock, no network, no randomness).

* **Names.**  A page is keyed by the *normalised* directory name: lower case,
  every run of characters outside ``[a-z0-9]`` becomes ``-``.  So ``avl_tree``
  (Ruby), ``avl-tree`` (Rust) and ``AvlTree`` (never) land on pages by this one
  rule, and ``Code128`` and ``code128`` cannot become two files on a
  case-insensitive disk.  Every directory still maps to exactly one page.
* **Text.**  From the README of the *canonical lane* (the first lane in
  ``LANE_PREFERENCE`` that has a README with a first paragraph): the first
  paragraph (or a ``## What it is`` section), and the ``## Install``,
  ``## Usage`` and ``## Limitations`` sections.  A missing section is recorded
  as absent and the page says "not documented yet".  ``docs/*.md`` files get a
  title and a one-paragraph summary.
* **Floor checks F1-F12 (VER31 section 5), per lane.**  Computed statically:
  tests present, F4 (``security-review.json``: outcome, open findings, and the
  SHA-256 of every file it lists), F5 (every claim of the report has passing fuzz
  and property evidence, exactly the gate's rule; lanes follow section 6.2),
  F6 (``evidence/bench-manifest.json``), F7 (README and CHANGELOG), F8 (zero
  third-party runtime dependencies, read from the manifest), F9 (manifest licence
  ``MIT`` and a ``LICENSE`` file in the package) and F10 (an assurance report
  exists; its ``--check`` and reproduction need CI, so a present report is
  ``not computed yet`` and an absent one is ``not met``).  F1-F3, F11 and F12
  need a CI job that does not record them yet and are never shown as anything
  but ``not computed yet``.
* **Rung.**  See above.
* **Backlog rows.**  Rows of ``code/specs/VER-BACKLOG.md`` and
  ``code/specs/VER-BACKLOG.d/*.md`` that name the package and are not marked
  done.  A row "names" a package when it contains the package name in backticks,
  as ``<lane>/<name>``, or as a plain word when the name contains a hyphen.  Short
  plain names (``graph``, ``heap``) are not matched in prose, because that would
  attach unrelated rows.
* **Install (PF-020c).**  A registry command is recorded only when
  ``code/specs/data/registry-publications.json`` (written by a CI job that does
  not exist yet) says that lane's version is on the registry.  Today it does not
  exist, so no lane shows a command.  Use-from-source lists the in-repo path and
  its local dependencies leaf-to-root, taken from the manifests' in-repo
  dependencies (the build tool's own resolver export, ``-emit-kiln-graph``,
  needs a Go build and a working tree, which would break the git-only rule).

Usage::

    python3 -I code/scripts/portfolio_packages.py [--as-of COMMIT] [--repo DIR]
                                                  [--out FILE | --check]

``--check`` recomputes at the commit recorded inside the file and compares byte
for byte (the same contract as ``portfolio_stats.py``).  Exit status: 0 written
or in sync, 1 stale under ``--check``, 2 usage or repository error.  Needs
Python 3.11 or newer (``tomllib``).
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

import tomllib

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_REL = "code/sites/data/portfolio-packages.json"
SCHEMA_VERSION = 1
PACKAGES_DIR = "code/packages"
TEST_PROGRAMS_DIR = "code/programs/typescript"
SPECS_DIR = "code/specs"
GATE_REL = "code/scripts/release_gate.py"
BUCKETS_REL = "code/assumptions/buckets-v1.json"
CATALOGUE_REL = "code/assumptions/catalogue-v1.json"
PUBLICATIONS_REL = "code/specs/data/registry-publications.json"
BACKLOG_FILE = "code/specs/VER-BACKLOG.md"
BACKLOG_DIR = "code/specs/VER-BACKLOG.d/"

#: The 18 host languages (the same list portfolio_stats.py uses for the headline).
HOST_LANGUAGES = (
    "c", "cpp", "csharp", "dart", "elixir", "fsharp", "go", "haskell", "java",
    "kotlin", "lua", "ocaml", "perl", "python", "ruby", "rust", "swift", "typescript",
)
#: Directories under code/packages that are not host languages (see portfolio_stats.py).
PROJECT_DIRS = ("mosaic", "starlark", "twig", "wasm")
#: Which lane's README speaks for the package when several have one.
LANE_PREFERENCE = HOST_LANGUAGES[::-1][:0] + (
    "python", "typescript", "rust", "go", "ruby", "elixir", "swift", "dart", "kotlin", "java",
    "csharp", "fsharp", "haskell", "lua", "perl", "ocaml", "c", "cpp", "wasm", "mosaic", "starlark", "twig",
)

#: VER31 section 5: the checks a page lists.  ``tests`` is not a VER31 row; it is
#: the "tests present" line the spec asks for beside F1.
FLOOR_STATIC = ("tests", "F4", "F5", "F6", "F7", "F8", "F9", "F10")
FLOOR_NOT_COMPUTED = ("F1", "F2", "F3", "F11", "F12")
MET, NOT_MET, NOT_YET = "met", "not met", "not computed yet"

MAX_WHAT = 600
MAX_SECTION = 2500
MAX_DOCS = 8
MAX_DOC_SUMMARY = 240
MAX_BACKLOG = 6
MAX_BACKLOG_TEXT = 200
MAX_SPECS = 6


class PackagesError(Exception):
    """A usage or repository problem; the message is printed and the exit status is 2."""


# ---------------------------------------------------------------------------
# Reading git
# ---------------------------------------------------------------------------


def norm(name: str) -> str:
    """The page key for a directory name: lower case, runs of other characters become ``-``."""
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


class Repo:
    """Read-only view of one commit, via ``git ls-tree`` and one ``git cat-file --batch``."""

    def __init__(self, root: Path, rev: str) -> None:
        self.root = root
        self.sha = self._git("rev-parse", "--verify", "--end-of-options", rev + "^{commit}").decode().strip()
        self.date = self._git("show", "-s", "--format=%cs", self.sha).decode().strip()
        self.entries: dict[str, tuple[str, str]] = {}
        self._batch: subprocess.Popen[bytes] | None = None

    def _git(self, *args: str) -> bytes:
        done = subprocess.run(["git", "-C", str(self.root), *args], capture_output=True, check=False)
        if done.returncode != 0:
            raise PackagesError(f"git {' '.join(args[:2])} failed: {done.stderr.decode(errors='replace').strip()}")
        return done.stdout

    def load(self, *prefixes: str) -> None:
        """Record every tracked path under ``prefixes`` as ``path -> (mode, blob sha)``."""
        out = self._git("ls-tree", "-r", "-z", "--full-tree", self.sha, "--", *prefixes)
        for record in out.split(b"\0"):
            if not record:
                continue
            meta, _, path = record.partition(b"\t")
            mode, _kind, blob = meta.decode().split(" ")
            self.entries[path.decode("utf-8", "surrogateescape")] = (mode, blob)

    def top_level(self) -> list[str]:
        """Names directly under the repository root."""
        out = self._git("ls-tree", "--name-only", "-z", self.sha)
        return sorted(n.decode() for n in out.split(b"\0") if n)

    def blob(self, path: str) -> bytes | None:
        entry = self.entries.get(path)
        if entry is None:
            return None
        if self._batch is None:
            self._batch = subprocess.Popen(
                ["git", "-C", str(self.root), "cat-file", "--batch"],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            )
        assert self._batch.stdin is not None and self._batch.stdout is not None
        self._batch.stdin.write(entry[1].encode() + b"\n")
        self._batch.stdin.flush()
        header = self._batch.stdout.readline().split()
        if len(header) != 3:
            raise PackagesError(f"git cat-file could not read {path}")  # pragma: no cover - the tree said it exists
        data = self._batch.stdout.read(int(header[2]))
        self._batch.stdout.read(1)
        return data

    def text(self, path: str) -> str | None:
        data = self.blob(path)
        return None if data is None else data.decode("utf-8", errors="replace")

    def is_symlink(self, path: str) -> bool:
        entry = self.entries.get(path)
        return entry is not None and entry[0] == "120000"

    def close(self) -> None:
        if self._batch is not None:
            assert self._batch.stdin is not None and self._batch.stdout is not None
            self._batch.stdin.close()
            self._batch.stdout.close()
            self._batch.wait()
            self._batch = None


# ---------------------------------------------------------------------------
# README text
# ---------------------------------------------------------------------------

#: What the products site's claims lint refuses in published text (claims.ts: EMAIL and HOME_PATH).
#: README text is copied verbatim into public pages, so the generator removes these rather than
#: letting the site's build fail on an example address; the count is recorded in the data.
EMAIL = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+")
HOME_PATH = re.compile(r"/Users/|/home/|[A-Za-z]:\\Users\\|~/")
REDACTIONS = [0]


def scrub(text: str) -> str:
    """Replace e-mail addresses and home-directory prefixes with fixed placeholders."""
    text, emails = EMAIL.subn("[email removed]", text)
    text, homes = HOME_PATH.subn("[home]/", text)
    REDACTIONS[0] += emails + homes
    return text


FENCE = re.compile(r"^\s*(```|~~~)")
HEADING = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")
INSTALL_TITLES = {"install", "installation"}
USAGE_TITLES = {"usage"}
LIMIT_TITLES = {"limitations", "known limitations"}
WHAT_TITLES = {"what it is"}


def heading_key(title: str) -> str:
    return re.sub(r"[^a-z ]+", "", title.lower()).strip()


def split_sections(text: str) -> tuple[list[str], dict[str, list[str]]]:
    """``(preamble lines, {section key: body lines})`` for the level-2 sections of a README.

    Headings inside a code fence are not headings (a shell example may start a
    line with ``#``).  A section ends at the next level-1 or level-2 heading.
    The first section with a given key wins.
    """
    preamble: list[str] = []
    sections: dict[str, list[str]] = {}
    current: list[str] | None = None
    fenced = False
    for line in text.splitlines():
        if FENCE.match(line):
            fenced = not fenced
        match = None if fenced else HEADING.match(line)
        if match is not None and len(match.group(1)) <= 2:
            key = heading_key(match.group(2)) if len(match.group(1)) == 2 else None
            current = None
            if key is not None and key not in sections:
                current = sections.setdefault(key, [])
            continue
        (preamble if current is None and not sections else current if current is not None else []).append(line)
    return preamble, sections


def clean_inline(text: str) -> str:
    """Plain words from one paragraph of Markdown: links and images become their text."""
    text = re.sub(r"!\[[^\]]*\]\([^)]*\)", "", text)
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"<[^>]+>", "", text)
    text = re.sub(r"\s+", " ", text)
    return text.strip()


def first_paragraph(lines: list[str]) -> str:
    """The first prose paragraph: not a heading, badge line, code, table, list or HTML."""
    block: list[str] = []
    fenced = False
    for line in [*lines, ""]:
        if FENCE.match(line):
            fenced = not fenced
            block = []
            continue
        if fenced:
            continue
        stripped = line.strip()
        if stripped == "":
            paragraph = clean_inline(" ".join(block))
            if block and len(paragraph) >= 12 and not block[0].lstrip().startswith(("|", "<", "- ", "* ", "+ ", "#", "    ")):
                return cap(paragraph, MAX_WHAT)
            block = []
            continue
        block.append(stripped[1:].strip() if stripped.startswith(">") else line)
    return ""


def cap(text: str, limit: int) -> str:
    """Cut at a sentence or word boundary at or before ``limit`` characters."""
    if len(text) <= limit:
        return text
    cut = text[:limit]
    stop = max(cut.rfind(". "), cut.rfind("; "))
    if stop >= limit // 2:
        return cut[: stop + 1]
    return cut[: cut.rfind(" ")].rstrip(",;:") + "..."


def cap_section(lines: list[str]) -> tuple[str, bool]:
    """A section body limited to ``MAX_SECTION`` characters, cut on a line boundary outside a fence."""
    while lines and not lines[0].strip():
        lines = lines[1:]
    while lines and not lines[-1].strip():
        lines = lines[:-1]
    out: list[str] = []
    size = 0
    fenced = False
    safe = 0  # length of `out` at the last point outside a fence
    for line in lines:
        if size + len(line) + 1 > MAX_SECTION:
            return "\n".join(out[:safe] if fenced else out).rstrip(), True
        out.append(line)
        size += len(line) + 1
        if FENCE.match(line):
            fenced = not fenced
        if not fenced:
            safe = len(out)
    return "\n".join(out), False


def read_readme(text: str) -> dict[str, object]:
    """The page-relevant parts of one README: ``what`` and the three sections."""
    preamble, sections = split_sections(scrub(text))
    what_lines = sections.get("what it is")
    what = first_paragraph(what_lines) if what_lines is not None else ""
    if not what:
        what = first_paragraph(preamble)
    out: dict[str, object] = {"what": what}
    for field_name, titles in (("install", INSTALL_TITLES), ("usage", USAGE_TITLES), ("limitations", LIMIT_TITLES)):
        body = next((sections[k] for k in sections if k in titles), None)
        if body is None:
            continue
        markdown, truncated = cap_section(body)
        if markdown:
            out[field_name] = {"md": markdown, "truncated": truncated}
    return out


def doc_summary(text: str, path: str) -> dict[str, str]:
    """Title (first level-1 heading, else the file name) and a one-paragraph summary of a ``docs/*.md``."""
    title = ""
    lines = scrub(text).splitlines()
    for line in lines:
        match = HEADING.match(line)
        if match is not None and len(match.group(1)) == 1:
            title = clean_inline(match.group(2))
            break
    body = [line for line in lines if not (HEADING.match(line) and line.startswith("# "))]
    return {
        "path": path,
        "title": title or PurePosixPath(path).stem,
        "summary": cap(first_paragraph(body), MAX_DOC_SUMMARY),
    }


# ---------------------------------------------------------------------------
# Manifests (F8 and F9 read these)
# ---------------------------------------------------------------------------


@dataclass
class Manifest:
    """What one manifest says.

    ``deps`` are the declared *runtime* dependencies as ``(name, local slug or None)``.  A
    slug is set when the manifest itself says the dependency is in this repository (a
    ``path`` or ``file:`` dependency); otherwise ``classify`` decides from the name.
    ``parsed`` is False when this lane has no dependency reader (F8 is then ``not computed
    yet``); ``licence_field`` is False when the ecosystem's manifest has no licence field.
    """

    name: str | None = None
    version: str | None = None
    licence: str | None = None
    deps: list[tuple[str, str | None]] = field(default_factory=list)
    parsed: bool = False
    licence_field: bool = False
    problem: str | None = None


def slug_of_path(path: str) -> str:
    """The package directory a dependency path points at, as a page key.

    ``../test-bootstrap`` -> ``test-bootstrap``; ``..\\Aes\\Aes.csproj`` -> ``aes`` (a project
    file names the directory that holds it).
    """
    parts = [p for p in re.split(r"[\\/]", path) if p not in ("", ".", "..")]
    if len(parts) > 1 and re.search(r"\.(cs|fs)proj$", parts[-1]):
        parts.pop()
    return norm(parts[-1]) if parts else ""


def cargo_manifest(text: str) -> Manifest:
    data = tomllib.loads(text)
    package = data.get("package", {})
    out = Manifest(package.get("name"), package.get("version") if isinstance(package.get("version"), str) else None,
                   package.get("license") if isinstance(package.get("license"), str) else None,
                   parsed=True, licence_field=True)
    tables: list[dict[str, object]] = [data.get("dependencies", {}), data.get("build-dependencies", {})]
    for target in data.get("target", {}).values():
        if isinstance(target, dict):
            tables += [target.get("dependencies", {}), target.get("build-dependencies", {})]
    for table in tables:
        for name, spec in table.items():
            path = spec.get("path") if isinstance(spec, dict) else None
            out.deps.append((name, slug_of_path(path) if isinstance(path, str) else None))
    return out


def npm_manifest(text: str) -> Manifest:
    data = json.loads(text)
    out = Manifest(data.get("name"), data.get("version"), data.get("license") if isinstance(data.get("license"), str) else None,
                   parsed=True, licence_field=True)
    for key in ("dependencies", "peerDependencies", "optionalDependencies"):
        for name, spec in (data.get(key) or {}).items():
            out.deps.append((name, slug_of_path(spec[5:]) if isinstance(spec, str) and spec.startswith("file:") else None))
    for name in data.get("bundleDependencies") or data.get("bundledDependencies") or []:
        out.deps.append((name, None))
    return out


def python_manifest(text: str) -> Manifest:
    project = tomllib.loads(text).get("project", {})
    out = Manifest(project.get("name"), project.get("version"), None, parsed=True, licence_field=True)
    value = project.get("license")
    out.licence = value if isinstance(value, str) else value.get("text") if isinstance(value, dict) else None
    for requirement in project.get("dependencies", []):
        match = re.match(r"[A-Za-z0-9][A-Za-z0-9._-]*", requirement)
        if match is not None:
            out.deps.append((match.group(0), None))
    return out


def go_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True)
    module = re.search(r"^module\s+(\S+)", text, re.MULTILINE)
    out.name = module.group(1) if module else None
    in_block = False
    for line in text.splitlines():
        stripped = line.split("//")[0].strip()
        if stripped.startswith("require ("):
            in_block = True
        elif in_block and stripped == ")":
            in_block = False
        elif in_block and stripped:
            out.deps.append((stripped.split()[0], None))
        elif stripped.startswith("require ") and "(" not in stripped:
            out.deps.append((stripped.split()[1], None))
    prefix = "github.com/adhithyan15/coding-adventures/code/packages/go/"
    out.deps = [(n, norm(n[len(prefix):]) if n.startswith(prefix) else None) for n, _ in out.deps]
    return out


def gemspec_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True, licence_field=True)
    name = re.search(r"\.name\s*=\s*[\"']([^\"']+)", text)
    out.name = name.group(1) if name else None
    licence = re.search(r"\.licenses?\s*=\s*\[?\s*[\"']([^\"']+)", text)
    out.licence = licence.group(1) if licence else None
    for match in re.finditer(r"^\s*\w+\.add(?:_runtime)?_dependency\s*\(?\s*[\"']([^\"']+)", text, re.MULTILINE):
        out.deps.append((match.group(1), None))
    return out


def mix_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True, licence_field=True)
    app = re.search(r"\bapp:\s*:(\w+)", text)
    out.name = app.group(1) if app else None
    version = re.search(r"\bversion:\s*\"([^\"]+)\"", text)
    out.version = version.group(1) if version else None
    licence = re.search(r"licenses:\s*\[\s*\"([^\"]+)\"", text)
    out.licence = licence.group(1) if licence else None
    block = re.search(r"defp deps do\s*\[(.*?)\n\s*\]\s*end", text, re.DOTALL)
    if block is not None:
        for entry in re.finditer(r"\{\s*:(\w+)([^}]*)\}", block.group(1)):
            options = entry.group(2)
            if re.search(r"only:\s*(:dev|:test|\[)", options):
                continue
            path = re.search(r"path:\s*\"([^\"]+)\"", options)
            out.deps.append((entry.group(1), slug_of_path(path.group(1)) if path else None))
    return out


def pubspec_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True)
    for key, attr in (("name", "name"), ("version", "version")):
        match = re.search(rf"^{key}:\s*(\S+)", text, re.MULTILINE)
        setattr(out, attr, match.group(1) if match else None)
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if line.rstrip() == "dependencies:"), None)
    if start is not None:
        name: str | None = None
        for line in lines[start + 1:]:
            if line.strip() == "" or line.lstrip().startswith("#"):
                continue
            if not line.startswith(" "):
                break
            indent = len(line) - len(line.lstrip())
            if indent == 2:
                key, _, rest = line.strip().partition(":")
                name = key
                if key != "flutter":
                    out.deps.append((key, None))
                if rest.strip().startswith("{") and "path:" in rest:
                    out.deps[-1] = (key, slug_of_path(rest.split("path:")[1].strip(" }\"'")))
            elif name and line.strip().startswith("path:") and out.deps and out.deps[-1][0] == name:
                out.deps[-1] = (name, slug_of_path(line.split(":", 1)[1].strip(" \"'")))
            elif name and line.strip().startswith("sdk:") and out.deps and out.deps[-1][0] == name:
                out.deps.pop()
    return out


def swift_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True)
    name = re.search(r"Package\s*\(\s*name:\s*\"([^\"]+)\"", text)
    out.name = name.group(1) if name else None
    for match in re.finditer(r"\.package\s*\(([^)]*)\)", text):
        args = match.group(1)
        path = re.search(r"path:\s*\"([^\"]+)\"", args)
        url = re.search(r"url:\s*\"([^\"]+)\"", args)
        if path:
            out.deps.append((slug_of_path(path.group(1)), slug_of_path(path.group(1))))
        elif url:
            out.deps.append((url.group(1), None))
    return out


def dotnet_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True, licence_field=True)
    for tag, attr in (("PackageId", "name"), ("Version", "version"), ("PackageLicenseExpression", "licence")):
        match = re.search(rf"<{tag}>([^<]+)</{tag}>", text)
        setattr(out, attr, match.group(1).strip() if match else None)
    for match in re.finditer(r"<ProjectReference\s+Include=\"([^\"]+)\"", text):
        out.deps.append((match.group(1), slug_of_path(match.group(1))))
    for match in re.finditer(r"<PackageReference\s+Include=\"([^\"]+)\"", text):
        out.deps.append((match.group(1), None))
    return out


def gradle_manifest(text: str, settings: str | None) -> Manifest:
    out = Manifest(parsed=True)
    version = re.search(r"^version\s*=\s*\"([^\"]+)\"", text, re.MULTILINE)
    out.version = version.group(1) if version else None
    for match in re.finditer(r"^\s*(?:implementation|api|runtimeOnly)\s*\(\s*\"([^\"]+)\"", text, re.MULTILINE):
        out.deps.append((match.group(1), None))
    for match in re.finditer(r"includeBuild\s*\(\s*\"([^\"]+)\"", settings or ""):
        out.deps.append((match.group(1), slug_of_path(match.group(1))))
    return out


def rockspec_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True, licence_field=True)
    for key, attr in (("package", "name"), ("version", "version")):
        match = re.search(rf"^{key}\s*=\s*\"([^\"]+)\"", text, re.MULTILINE)
        setattr(out, attr, match.group(1) if match else None)
    licence = re.search(r"license\s*=\s*\"([^\"]+)\"", text)
    out.licence = licence.group(1) if licence else None
    block = re.search(r"^dependencies\s*=\s*\{(.*?)\}", text, re.MULTILINE | re.DOTALL)
    for entry in re.findall(r"\"([^\"]+)\"", block.group(1) if block else ""):
        name = entry.split()[0]
        if name != "lua":
            out.deps.append((name, None))
    return out


def opam_manifest(text: str) -> Manifest:
    out = Manifest(parsed=True, licence_field=True)
    for key, attr in (("name", "name"), ("version", "version"), ("license", "licence")):
        match = re.search(rf"^{key}:\s*\"([^\"]+)\"", text, re.MULTILINE)
        setattr(out, attr, match.group(1) if match else None)
    block = re.search(r"^depends:\s*\[(.*?)^\]", text, re.MULTILINE | re.DOTALL)
    for match in re.finditer(r"\"([^\"]+)\"\s*(\{[^}]*\})?", block.group(1) if block else ""):
        name, constraint = match.group(1), match.group(2) or ""
        if name in ("ocaml", "dune") or re.search(r"with-test|with-dev-setup|with-doc|build\b", constraint):
            continue
        out.deps.append((name, None))
    return out


def cpan_manifest(text: str, makefile: str | None) -> Manifest:
    """cpanfile requirements.  ``parsed`` stays False: a requirement such as ``Scalar::Util`` is a
    core module that ships with Perl, and nothing here can tell core from CPAN, so F8 is not
    computed for Perl rather than guessed."""
    out = Manifest(parsed=False, licence_field=makefile is not None)
    licence = re.search(r"LICENSE\s*=>\s*'([^']+)'", makefile or "")
    out.licence = licence.group(1) if licence else None
    depth_zero = re.sub(r"^on\s+'[^']+'\s*=>\s*sub\s*\{.*?^\};", "", text, flags=re.MULTILINE | re.DOTALL)
    for match in re.finditer(r"^requires\s+'([^']+)'", depth_zero, re.MULTILINE):
        if match.group(1) != "perl":
            out.deps.append((match.group(1), None))
    return out


#: lane -> (manifest file name or glob suffix, reader).  A reader takes ``(repo, files)``.
def find_manifest(repo: Repo, base: str, files: set[str], lane: str) -> Manifest:
    """Read this lane's manifest; a lane with no reader or no manifest says so, never guesses."""
    def one(suffix: str) -> str | None:
        hits = sorted(f for f in files if "/" not in f and f.endswith(suffix))
        return hits[-1] if hits else None

    def read(rel: str | None) -> str | None:
        return None if rel is None else repo.text(f"{base}/{rel}")

    try:
        if lane in ("rust", "wasm", "mosaic"):
            text = read("Cargo.toml" if "Cargo.toml" in files else None)
            return cargo_manifest(text) if text is not None else Manifest(problem="no Cargo.toml")
        if lane == "typescript":
            text = read("package.json" if "package.json" in files else None)
            return npm_manifest(text) if text is not None else Manifest(problem="no package.json")
        if lane == "python":
            text = read("pyproject.toml" if "pyproject.toml" in files else None)
            return python_manifest(text) if text is not None else Manifest(problem="no pyproject.toml")
        if lane == "go":
            text = read("go.mod" if "go.mod" in files else None)
            return go_manifest(text) if text is not None else Manifest(problem="no go.mod")
        if lane == "ruby":
            text = read(one(".gemspec"))
            return gemspec_manifest(text) if text is not None else Manifest(problem="no gemspec")
        if lane == "elixir":
            text = read("mix.exs" if "mix.exs" in files else None)
            return mix_manifest(text) if text is not None else Manifest(problem="no mix.exs")
        if lane == "dart":
            text = read("pubspec.yaml" if "pubspec.yaml" in files else None)
            return pubspec_manifest(text) if text is not None else Manifest(problem="no pubspec.yaml")
        if lane == "swift":
            text = read("Package.swift" if "Package.swift" in files else None)
            return swift_manifest(text) if text is not None else Manifest(problem="no Package.swift")
        if lane in ("csharp", "fsharp"):
            text = read(one(".csproj" if lane == "csharp" else ".fsproj"))
            return dotnet_manifest(text) if text is not None else Manifest(problem="no project file")
        if lane in ("java", "kotlin"):
            text = read("build.gradle.kts" if "build.gradle.kts" in files else None)
            if text is None:
                return Manifest(problem="no build.gradle.kts")
            return gradle_manifest(text, read("settings.gradle.kts" if "settings.gradle.kts" in files else None))
        if lane == "lua":
            text = read(one(".rockspec"))
            return rockspec_manifest(text) if text is not None else Manifest(problem="no rockspec")
        if lane == "ocaml":
            text = read(one(".opam"))
            return opam_manifest(text) if text is not None else Manifest(problem="no opam file")
        if lane == "perl":
            text = read("cpanfile" if "cpanfile" in files else None)
            if text is None:
                return Manifest(problem="no cpanfile")
            return cpan_manifest(text, read("Makefile.PL" if "Makefile.PL" in files else None))
    except (tomllib.TOMLDecodeError, json.JSONDecodeError, ValueError, TypeError, AttributeError) as error:
        return Manifest(problem=f"manifest did not parse ({type(error).__name__})")
    return Manifest(problem="no dependency reader for this lane yet")


#: In-repo naming conventions: a dependency named like this is one of ours.
LOCAL_PREFIXES = ("@coding-adventures/", "coding-adventures-", "coding_adventures_", "coding-adventures.", "codingadventures.")


def classify(manifest: Manifest, lane_slugs: set[str]) -> tuple[list[str], list[str], list[str]]:
    """``(third-party names, local slugs found in this lane, local slugs with no directory here)``."""
    third: list[str] = []
    local: list[str] = []
    missing: list[str] = []
    for name, hint in manifest.deps:
        slug = hint
        if slug is None:
            lowered = name.lower()
            prefix = next((p for p in LOCAL_PREFIXES if lowered.startswith(p)), None)
            slug = norm(lowered[len(prefix):]) if prefix else None
        if slug is None:
            third.append(name)
        elif slug in lane_slugs:
            local.append(slug)
        else:
            missing.append(slug)
    return sorted(set(third)), sorted(set(local)), sorted(set(missing))


# ---------------------------------------------------------------------------
# The release gate's ladder
# ---------------------------------------------------------------------------


class Ladder:
    """The claim ladder, computed by the release gate's own functions at the same commit.

    The gate source and the two assumption files are read from git at the as-of
    commit and loaded from a temporary directory.  If anything about that fails
    the ladder is *unavailable* and every rung says so; it is never approximated.
    """

    def __init__(self, repo: Repo) -> None:
        self.module = None
        self.buckets = None
        self.problem: str | None = None
        self._tmp = tempfile.TemporaryDirectory()
        try:
            for rel in (GATE_REL, BUCKETS_REL, CATALOGUE_REL):
                data = repo.blob(rel)
                if data is None:
                    raise PackagesError(f"{rel} is not in the tree")
                target = Path(self._tmp.name) / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data)
            helpers = self._snapshot_helpers(repo)
            spec = importlib.util.spec_from_file_location("ca_release_gate_snapshot", Path(self._tmp.name) / GATE_REL)
            assert spec is not None and spec.loader is not None
            module = importlib.util.module_from_spec(spec)
            sys.modules[spec.name] = module
            self._exec_isolated(spec, module, helpers)
            self.module = module
            self.buckets = module.load_buckets(Path(self._tmp.name) / BUCKETS_REL, Path(self._tmp.name) / CATALOGUE_REL)
        except Exception as error:  # noqa: BLE001 - the gate is repository code of any shape; fail closed
            self.problem = f"{type(error).__name__}: {error}"[:160]

    # The gate is not one file.  Since #21385 it imports its sibling
    # ``ver35_candidate`` from its own directory, so a snapshot holding only
    # ``release_gate.py`` cannot be loaded under ``python3 -I`` (the CI mode),
    # and without ``-I`` it silently imported the *live* sibling instead of the
    # one at the as-of commit.  Either way the ladder disagreed between runs.
    #
    # So the snapshot also carries every module the gate imports by bare name
    # that exists as ``code/scripts/<name>.py`` at the same commit, followed
    # transitively.  Standard-library names never match a file there, so they
    # are left alone.
    _IMPORT = re.compile(r"^[ \t]*(?:import|from)[ \t]+([A-Za-z_][A-Za-z0-9_]*)", re.MULTILINE)

    def _snapshot_helpers(self, repo: Repo) -> list[str]:
        scripts_dir = PurePosixPath(GATE_REL).parent
        pending = [PurePosixPath(GATE_REL).stem]
        seen: set[str] = set()
        helpers: list[str] = []
        while pending:
            name = pending.pop()
            if name in seen:
                continue
            seen.add(name)
            rel = f"{scripts_dir}/{name}.py"
            if rel not in repo.entries:
                repo.load(rel)  # only this exact path; a stdlib name finds nothing
            data = repo.blob(rel)
            if data is None:
                continue
            if name != PurePosixPath(GATE_REL).stem:
                target = Path(self._tmp.name) / str(scripts_dir) / f"{name}.py"
                target.write_bytes(data)
                helpers.append(name)
            pending.extend(self._IMPORT.findall(data.decode("utf-8", "replace")))
        return sorted(helpers)

    def _exec_isolated(self, spec: object, module: object, helpers: list[str]) -> None:
        """Run the gate so its helpers resolve to the snapshot and nothing leaks.

        Any already-imported module with a helper's name is set aside first (so
        the snapshot copy is the one bound), and afterwards ``sys.path`` and
        ``sys.modules`` are put back exactly: the gate keeps its own references.
        """
        snapshot_dir = str(Path(self._tmp.name) / str(PurePosixPath(GATE_REL).parent))
        saved_path = list(sys.path)
        saved_modules = {name: sys.modules.pop(name) for name in helpers if name in sys.modules}
        sys.path.insert(0, snapshot_dir)
        try:
            spec.loader.exec_module(module)  # type: ignore[attr-defined]
        finally:
            sys.path[:] = saved_path
            for name in helpers:
                sys.modules.pop(name, None)
            sys.modules.update(saved_modules)

    def close(self) -> None:
        sys.modules.pop("ca_release_gate_snapshot", None)
        self._tmp.cleanup()

    def tier(self, report: dict[str, object]) -> tuple[str | None, str | None]:
        """``(claim tier, why not)``: the weakest claim's rung, computed with no sign-off."""
        if self.problem is not None:
            return None, f"the release gate could not be loaded ({self.problem})"
        try:
            claims = report.get("claims") or []
            rungs = [self.module.claim_rung(claim, self.buckets, set())["rung"] for claim in claims]
            return self.module.weakest(rungs), None
        except Exception as error:  # noqa: BLE001 - GateError and malformed reports alike
            return None, str(error)[:160]


# ---------------------------------------------------------------------------
# Per-lane facts
# ---------------------------------------------------------------------------

TEST_DIRS = {"tests", "test", "spec", "specs", "t", "__tests__", "Tests", "UnitTests"}
TEST_FILE = re.compile(r"(_test\.|\.test\.|\.spec\.|(^|/)test_[^/]*\.py$|Tests?\.[a-z]+$|_spec\.rb$)")
RUST_TEST = re.compile(r"#\[(cfg\(test\)|test)\]")


def is_test_file(rel: str) -> bool:
    parts = rel.split("/")
    return any(part in TEST_DIRS for part in parts[:-1]) or bool(TEST_FILE.search(rel))


def has_tests(repo: Repo, base: str, files: set[str], lane: str) -> tuple[str, str]:
    for rel in sorted(files):
        if is_test_file(rel):
            return MET, f"test files found (for example {rel})"
    if lane == "typescript":
        # A package the test runner depends on keeps its tests outside itself,
        # in the program named exactly <name>-test-cli, so the runner never
        # tests its own dependencies.  Only that one directory counts.
        program = f"{TEST_PROGRAMS_DIR}/{base.rsplit('/', 1)[-1]}-test-cli/"
        for path in sorted(repo.entries):
            if path.startswith(program) and is_test_file(path[len(program):]):
                return MET, f"test files found in the package's test program (for example {path})"
    if lane in ("rust", "wasm", "mosaic"):
        for rel in sorted(f for f in files if f.endswith(".rs"))[:40]:
            text = repo.text(f"{base}/{rel}")
            if text is not None and RUST_TEST.search(text):
                return MET, f"unit tests inside {rel}"
    return NOT_MET, "no test directory, test file or inline test found"


def licence_check(repo: Repo, base: str, files: set[str], manifest: Manifest) -> tuple[str, str]:
    """F9: manifest licence ``MIT`` and a ``LICENSE`` file saying so, inside the package."""
    if "LICENSE" not in files:
        return NOT_MET, "no LICENSE file in the package"
    text = None if repo.is_symlink(f"{base}/LICENSE") else repo.text(f"{base}/LICENSE")
    if text is None or "MIT License" not in text:
        return NOT_MET, "LICENSE is not an MIT licence text"
    if not manifest.licence_field:
        return NOT_YET, "LICENSE present; this ecosystem's manifest has no licence field to check"
    if manifest.licence == "MIT":
        return MET, "manifest licence MIT and LICENSE present"
    return NOT_MET, f"manifest licence is {manifest.licence!r}, not 'MIT'"


def security_check(repo: Repo, base: str, files: set[str]) -> tuple[str, str]:
    """F4 from the record alone: outcome, open findings and the digest of every listed file."""
    if "security-review.json" not in files:
        return NOT_MET, "no security-review.json"
    try:
        record = json.loads(repo.text(f"{base}/security-review.json") or "")
        listed = record["files"]
        if not isinstance(listed, dict) or record.get("outcome") != "pass":
            return NOT_MET, f"review outcome is {record.get('outcome')!r}"
        open_bad = [f for f in record.get("findings", []) if f.get("status") not in ("fixed", "accepted", "not-applicable")
                    and f.get("severity") in ("high", "critical")]
        if open_bad:
            return NOT_MET, f"{len(open_bad)} open high or critical finding(s)"
        stale = []
        derived = []
        for rel, digest in sorted(listed.items()):
            if "#" in rel:  # a digest of a derived view (code/packages/rust/Cargo.toml#settings): the gate computes it
                derived.append(rel)
                continue
            data = repo.blob(rel)
            if data is None or hashlib.sha256(data).hexdigest() != digest:
                stale.append(rel)
        if stale:
            return NOT_MET, f"{len(stale)} reviewed file(s) changed or missing since the review"
        if derived:
            return NOT_YET, "every listed file matches its digest; the workspace-settings digest is computed by the release gate only"
        return MET, f"outcome pass, every one of {len(listed)} listed files matches its digest; the release gate also computes the required scope"
    except (KeyError, TypeError, ValueError, AttributeError):
        return NOT_MET, "security-review.json does not parse as a review record"


def bench_check(repo: Repo, base: str, files: set[str]) -> tuple[str, str]:
    """F6: ``evidence/bench-manifest.json`` with the right schema and a passing entry."""
    if "evidence/bench-manifest.json" not in files:
        return NOT_MET, "no evidence/bench-manifest.json"
    try:
        doc = json.loads(repo.text(f"{base}/evidence/bench-manifest.json") or "")
        passing = [t for t in doc.get("tests") or [] if t.get("verdict") == "pass"]
        if doc.get("schema") == "warrant-bench-evidence-v1" and passing:
            return MET, f"{len(passing)} passing benchmark entries"
        return NOT_MET, "bench manifest has the wrong schema or no passing entry"
    except (ValueError, TypeError, AttributeError):
        return NOT_MET, "bench manifest does not parse"


def readme_check(files: set[str]) -> tuple[str, str]:
    changelog = "CHANGELOG.md" in files or "CHANGELOG.d/_meta.md" in files
    if "README.md" in files and changelog:
        return MET, "README.md and a changelog present; the release gate also checks the changelog names the version"
    missing = [n for n, ok in (("README.md", "README.md" in files), ("CHANGELOG.md or CHANGELOG.d/_meta.md", changelog)) if not ok]
    return NOT_MET, "missing " + " and ".join(missing)


def dep_check(manifest: Manifest, third: list[str]) -> tuple[str, str]:
    if manifest.problem is not None:
        return NOT_YET, manifest.problem
    if not manifest.parsed:
        return NOT_YET, "no dependency reader for this lane yet"
    if third:
        shown = ", ".join(third[:5]) + (f" and {len(third) - 5} more" if len(third) > 5 else "")
        return NOT_MET, f"third-party runtime dependencies: {shown}"
    return MET, "no third-party runtime dependency declared"


# ---------------------------------------------------------------------------
# Building the data
# ---------------------------------------------------------------------------

REPORT_RE = re.compile(r"^code/packages/([^/]+)/([^/]+)/assurance_report\.json$")


def package_dirs(repo: Repo) -> dict[tuple[str, str], set[str]]:
    """``{(lane, directory): files relative to it}`` for every directory under code/packages."""
    out: dict[tuple[str, str], set[str]] = {}
    for path in repo.entries:
        parts = path.split("/")
        if len(parts) < 5 or parts[0] != "code" or parts[1] != "packages":
            continue
        lane, name = parts[2], parts[3]
        if name.startswith("."):
            continue
        out.setdefault((lane, name), set()).add("/".join(parts[4:]))
    return out


def load_reports(repo: Repo, ladder: Ladder) -> tuple[dict[str, dict[str, object]], dict[str, dict[str, object]]]:
    """``(host reports by 'lane/dir', lane rows by 'lane/dir' -> row plus the parent's name)``."""
    own: dict[str, dict[str, object]] = {}
    lanes: dict[str, dict[str, object]] = {}
    for path in sorted(repo.entries):
        match = REPORT_RE.match(path)
        if match is None:
            continue
        key = f"{match.group(1)}/{match.group(2)}"
        try:
            report = json.loads(repo.text(path) or "")
            if not isinstance(report, dict):
                raise TypeError("not an object")
        except (ValueError, TypeError):
            own[key] = {"problem": "assurance_report.json does not parse"}
            continue
        tier, why = ladder.tier(report)
        own[key] = {
            "path": path,
            "verdict": report.get("verdict") if isinstance(report.get("verdict"), str) else None,
            "claims": len(report.get("claims") or []),
            "tier": tier,
            "why": why,
            "fuzzProperty": [c.get("id") for c in report.get("claims") or []
                             if not all(isinstance(c.get(k), dict) and c[k].get("status") == "pass" for k in ("fuzz", "property"))],
        }
        for row in report.get("lanes") or []:
            if isinstance(row, dict) and isinstance(row.get("package"), str):
                lanes[row["package"]] = {"rung": row.get("rung"), "parent": key}
    return own, lanes


def lane_record(repo: Repo, lane: str, name: str, files: set[str], lane_slugs: dict[str, set[str]],
                own: dict[str, dict[str, object]], lane_rows: dict[str, dict[str, object]],
                publications: dict[str, dict[str, str]]) -> dict[str, object]:
    base = f"{PACKAGES_DIR}/{lane}/{name}"
    key = f"{lane}/{name}"
    manifest = find_manifest(repo, base, files, lane)
    third, local, missing = classify(manifest, lane_slugs.get(lane, set()))
    report = own.get(key)
    row = lane_rows.get(key)
    parent = own.get(str(row["parent"])) if row else None

    floor: dict[str, list[str]] = {}
    floor["tests"] = list(has_tests(repo, base, files, lane))
    floor["F4"] = list(security_check(repo, base, files))
    # F5.  A host package: the gate's own rule over its claims.  A lane (section 6.2)
    # needs its own property and fuzz suites; the gate only reads that for TypeScript.
    if report is not None and "problem" not in report:
        bad = report["fuzzProperty"]
        floor["F5"] = [NOT_MET, f"claims without passing fuzz and property evidence: {', '.join(map(str, bad[:5]))}"] if bad \
            else [MET, f"every one of {report['claims']} claims has passing fuzz and property evidence"]
    elif row is not None and lane == "typescript":
        scripts = (json.loads(repo.text(f"{base}/package.json") or "{}") if "package.json" in files else {}).get("scripts") or {}
        missing_scripts = [s for s in ("test:property", "test:fuzz") if s not in scripts]
        floor["F5"] = [NOT_MET, f"lane package lacks scripts: {', '.join(missing_scripts)}"] if missing_scripts \
            else [MET, "test:property and test:fuzz suites declared"]
    elif row is not None:
        floor["F5"] = [NOT_YET, "the gate reads lane property and fuzz suites for TypeScript only"]
    else:
        floor["F5"] = [NOT_MET, "no assurance report"]
    floor["F6"] = list(bench_check(repo, base, files))
    floor["F7"] = list(readme_check(files))
    floor["F8"] = list(dep_check(manifest, third))
    floor["F9"] = list(licence_check(repo, base, files, manifest))
    has_report = report is not None or row is not None
    floor["F10"] = [NOT_YET, "a report is present; its --check and evidence reproduction run in CI only"] if has_report \
        else [NOT_MET, "no assurance report"]

    rung: dict[str, object] | None = None
    if report is not None:
        rung = {"tier": report.get("tier"), "verdict": report.get("verdict"), "claims": report.get("claims"),
                "why": report.get("why") or report.get("problem"), "report": report.get("path")}
    elif row is not None:
        live = row["rung"] == "live"
        rung = {"tier": "tested" if live else None, "verdict": parent.get("verdict") if parent else None,
                "claims": parent.get("claims") if parent else None, "report": parent.get("path") if parent else None,
                "why": None if live else f"the report lists this lane as {row['rung']!r}, which is not on the ladder",
                "lane": True}

    docs_files = sorted(f for f in files if re.fullmatch(r"docs/[^/]+\.md", f))
    publication = publications.get(key)
    return {
        "lane": lane,
        "dir": name,
        "manifestName": manifest.name,
        "version": manifest.version,
        "licence": manifest.licence,
        "manifestProblem": manifest.problem,
        "thirdParty": third,
        "local": local,
        "unresolvedLocal": missing,
        "floor": floor,
        "rung": rung,
        "docsFiles": docs_files,
        "registry": publication,
    }


STATE_CODE = {MET: 0, NOT_MET: 1, NOT_YET: 2}


def compact(packages: list[dict[str, object]]) -> list[str]:
    """Shrink the lane records and intern the repeated check explanations.

    The page needs a state and a sentence for every check of every lane, and the
    sentences repeat thousands of times ("no assurance report"), so each check
    becomes ``[state, index]`` into one sorted ``details`` list (states: 0 met,
    1 not met, 2 not computed yet).  Empty fields are dropped.
    """
    details = sorted({str(v[1]) for p in packages for lane in p["lanes"] for v in lane["floor"].values()})  # type: ignore[attr-defined]
    index = {text: i for i, text in enumerate(details)}
    for package in packages:
        for lane in package["lanes"]:  # type: ignore[attr-defined]
            lane["floor"] = {k: [STATE_CODE[v[0]], index[v[1]]] for k, v in lane["floor"].items()}
            for key in [k for k, v in lane.items() if v in (None, [], False, "")]:
                del lane[key]
    return details


def order_leaf_to_root(start: list[str], graph: dict[str, list[str]]) -> tuple[list[str], bool]:
    """Dependencies of ``start`` leaf first (post-order, ties by name); ``True`` if a cycle was cut."""
    out: list[str] = []
    state: dict[str, int] = {}
    cyclic = False

    def visit(node: str) -> None:
        nonlocal cyclic
        if state.get(node) == 2:
            return
        if state.get(node) == 1:
            cyclic = True
            return
        state[node] = 1
        for dep in sorted(graph.get(node, [])):
            visit(dep)
        state[node] = 2
        out.append(node)

    for dep in sorted(start):
        visit(dep)
    return out, cyclic


def parse_backlog_rows(text: str, path: str) -> list[dict[str, str]]:
    """Table rows of a backlog file that are not marked done: ``id``, ``file``, ``text``, ``line``."""
    rows = []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.startswith("|") or re.fullmatch(r"\|[\s:|-]*", line):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 2 or cells[0].lower() in ("id", "item", "group", "lane", "work", "#"):
            continue
        head = " ".join(cells[:2]).lower()
        if re.search(r"\b(done|merged|closed|complete|completed|fixed)\b", head):
            continue
        body = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", " | ".join(cells))
        rows.append({"id": scrub(re.sub(r"[`*]", "", cells[0])[:40]), "file": path, "line": str(number),
                     "text": scrub(cap(re.sub(r"[`*]", "", body), MAX_BACKLOG_TEXT)), "raw": line})
    return rows


def backlog_matches(rows: list[dict[str, str]], names: set[str], slug: str) -> list[dict[str, str]]:
    patterns = []
    for name in sorted(names | {slug}):
        escaped = re.escape(name)
        patterns.append(re.compile(rf"`{escaped}`|[a-z]+/{escaped}(?![\w-])"))
        if "-" in name or "_" in name:
            patterns.append(re.compile(rf"(?<![\w/`-]){escaped}(?![\w-])"))
    hits = [r for r in rows if any(p.search(r["raw"]) for p in patterns)]
    return [{k: v for k, v in r.items() if k != "raw"} for r in hits]


SPEC_ID = re.compile(r"^(?:[A-Za-z]*\d+[a-z]?[A-Za-z0-9]*[-_ ])+")


def spec_stem(name: str) -> str:
    return norm(SPEC_ID.sub("", PurePosixPath(name).stem))


def build(repo: Repo) -> dict[str, object]:
    REDACTIONS[0] = 0
    repo.load(PACKAGES_DIR, SPECS_DIR, TEST_PROGRAMS_DIR, "code/scripts/release_gate.py", "code/assumptions")
    dirs = package_dirs(repo)
    ladder = Ladder(repo)
    try:
        own, lane_rows = load_reports(repo, ladder)
    finally:
        ladder.close()
    publications_text = repo.text(PUBLICATIONS_REL)
    publications = json.loads(publications_text) if publications_text else {}

    lane_slugs: dict[str, set[str]] = {}
    for lane, name in dirs:
        lane_slugs.setdefault(lane, set()).add(norm(name))

    unknown = sorted({lane for lane, _ in dirs} - set(HOST_LANGUAGES) - set(PROJECT_DIRS))
    if unknown:
        raise PackagesError(f"unclassified directories under {PACKAGES_DIR}: {unknown}; classify them like portfolio_stats.py does")

    # Backlog rows: read once, matched per package below.
    backlog_rows: list[dict[str, str]] = []
    for path in sorted(repo.entries):
        if path == BACKLOG_FILE or (path.startswith(BACKLOG_DIR) and path.endswith(".md")):
            backlog_rows += parse_backlog_rows(repo.text(path) or "", path)
    specs = sorted(p for p in repo.entries if p.startswith(SPECS_DIR + "/") and p.count("/") == 2 and p.endswith(".md"))
    spec_by_stem: dict[str, list[str]] = {}
    for path in specs:
        spec_by_stem.setdefault(spec_stem(path), []).append(path)

    # Group directories by page key.
    by_slug: dict[str, list[tuple[str, str]]] = {}
    for lane, name in sorted(dirs):
        by_slug.setdefault(norm(name), []).append((lane, name))

    records: dict[str, dict[str, dict[str, object]]] = {}
    for slug, members in by_slug.items():
        for lane, name in members:
            records.setdefault(slug, {})[f"{lane}/{name}"] = lane_record(
                repo, lane, name, dirs[(lane, name)], lane_slugs, own, lane_rows, publications)

    # Local dependency graph per lane, for leaf-to-root closures.
    graphs: dict[str, dict[str, list[str]]] = {}
    for slug, lanes in records.items():
        for record in lanes.values():
            graphs.setdefault(str(record["lane"]), {})[slug] = list(record["local"])  # type: ignore[arg-type]

    packages = []
    for slug in sorted(records):
        lanes = records[slug]
        ordered = sorted(lanes.values(), key=lambda r: (str(r["lane"]), str(r["dir"])))
        order = {lane: i for i, lane in enumerate(LANE_PREFERENCE)}
        canonical: dict[str, object] = {"what": ""}
        canonical_lane = None
        docs: list[dict[str, str]] = []
        readme_sections: dict[str, list[str]] = {}
        readme_refs: list[str] = []
        for record in sorted(ordered, key=lambda r: (order.get(str(r["lane"]), 99), str(r["dir"]))):
            base = f"{PACKAGES_DIR}/{record['lane']}/{record['dir']}"
            text = repo.text(f"{base}/README.md")
            if text is None:
                continue
            parsed = read_readme(text)
            readme_sections[f"{record['lane']}/{record['dir']}"] = [k for k in ("install", "usage", "limitations") if k in parsed]
            readme_refs += re.findall(r"specs/([A-Za-z0-9_.-]+\.md)", text)
            if canonical_lane is None and parsed["what"]:
                canonical, canonical_lane = parsed, f"{record['lane']}/{record['dir']}"
            for doc in record["docsFiles"]:  # type: ignore[attr-defined]
                if len(docs) < MAX_DOCS:
                    doc_text = repo.text(f"{base}/{doc}")
                    if doc_text is not None:
                        docs.append(doc_summary(doc_text, f"{base}/{doc}"))
        names = {str(r["dir"]) for r in ordered} | {norm(str(r["dir"])) for r in ordered}
        spec_paths = sorted({p for p in spec_by_stem.get(slug, []) if True} | {
            f"{SPECS_DIR}/{ref}" for ref in readme_refs if f"{SPECS_DIR}/{ref}" in repo.entries})
        if "-" in slug:
            spec_paths = sorted(set(spec_paths) | {p for stem, ps in spec_by_stem.items()
                                                   if stem.startswith(slug + "-") for p in ps})

        for record in ordered:
            lane = str(record["lane"])
            closure, cyclic = order_leaf_to_root(list(record["local"]), graphs.get(lane, {}))  # type: ignore[arg-type]
            closure = [c for c in closure if c != slug]
            dir_of = {s: min(d for ln, d in by_slug[s] if ln == lane) for s in closure if s in by_slug}
            record["fromSource"] = [dir_of.get(c, c) for c in closure]
            record["cycle"] = cyclic
            del record["docsFiles"]
        have = {str(r["lane"]) for r in ordered}
        packages.append({
            "slug": slug,
            "what": canonical.get("what", ""),
            "whatFrom": canonical_lane,
            "readmeSections": {k: v for k, v in sorted(readme_sections.items()) if v},
            "docs": docs,
            "specs": spec_paths[:MAX_SPECS],
            "backlog": backlog_matches(backlog_rows, names, slug)[:MAX_BACKLOG],
            "backlogTotal": len(backlog_matches(backlog_rows, names, slug)),
            "missingLanes": [lane for lane in HOST_LANGUAGES if lane not in have],
            "lanes": ordered,
            **{k: canonical[k] for k in ("install", "usage", "limitations") if k in canonical},
        })

    root = repo.top_level()
    details = compact(packages)
    return {
        "schemaVersion": SCHEMA_VERSION,
        "commit": repo.sha,
        "commitDate": repo.date,
        "method": (
            "Read from `git ls-tree` and `git cat-file` at `commit`, never from the working tree. A page is keyed by the "
            "lower-cased directory name with runs of other characters turned into '-'. Floor checks are computed from files "
            "as VER31 section 5 describes (F1-F3, F11 and F12 are not computed yet); the rung is computed by the release "
            "gate's own claim_rung and weakest functions; nothing is typed by hand."
        ),
        "hostLanes": list(HOST_LANGUAGES),
        "projectDirs": sorted({lane for lane, _ in dirs} & set(PROJECT_DIRS)),
        "details": details,
        "floorStatic": list(FLOOR_STATIC),
        "floorNotComputed": list(FLOOR_NOT_COMPUTED),
        "rootLicence": any(re.fullmatch(r"(LICENSE|LICENCE|COPYING)(\.[A-Za-z]+)?", n) for n in root),
        "directories": len(dirs),
        "redactions": REDACTIONS[0],
        "packages": packages,
    }


def render_json(data: dict[str, object]) -> str:
    """One package per line, so a diff of the file shows which packages changed."""
    packages = data["packages"]
    head = {k: v for k, v in data.items() if k != "packages"}
    lines = [json.dumps(p, ensure_ascii=False, separators=(",", ":"), sort_keys=True) for p in packages]  # type: ignore[union-attr]
    return json.dumps(head, ensure_ascii=False, sort_keys=True, indent=1)[:-2] + ',\n "packages": [\n' + ",\n".join(lines) + "\n ]\n}\n"


def generate(repo_dir: Path, as_of: str) -> str:
    repo = Repo(repo_dir, as_of)
    try:
        return render_json(build(repo))
    finally:
        repo.close()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--repo", type=Path, default=REPO_ROOT)
    parser.add_argument("--as-of", default="HEAD", help="commit to read (default HEAD)")
    parser.add_argument("--out", type=Path, default=None, help=f"default <repo>/{OUT_REL}")
    parser.add_argument("--check", action="store_true", help="change nothing; exit 1 if the file is stale")
    args = parser.parse_args(argv)
    out = args.out or args.repo / OUT_REL
    try:
        if args.check:
            if not out.exists():
                print(f"portfolio_packages: {out} is missing; generate it", file=sys.stderr)
                return 1
            current = out.read_text(encoding="utf-8")
            recorded = json.loads(current).get("commit")
            if not isinstance(recorded, str):
                print("portfolio_packages: the file records no commit", file=sys.stderr)
                return 1
            if generate(args.repo, recorded) != current:
                print(f"portfolio_packages: {out} is stale; regenerate it", file=sys.stderr)
                return 1
            print("portfolio_packages: in sync")
            return 0
        text = generate(args.repo, args.as_of)
    except (PackagesError, ValueError) as error:
        print(f"portfolio_packages: {error}", file=sys.stderr)
        return 2
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(text, encoding="utf-8")
    print(f"portfolio_packages: wrote {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
