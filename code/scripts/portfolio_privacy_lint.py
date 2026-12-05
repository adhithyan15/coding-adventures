"""Privacy lint for published portfolio content (PF-008).

Everything under the site and blog is public the moment it deploys, and git
history makes a mistake permanent.  This lint reads files (or whole directories)
and refuses four kinds of leak:

``PV-01`` absolute home-directory paths: ``/Users/<name>``, ``/home/<name>``,
          ``C:\\Users\\<name>``.  They disclose a login name and a machine layout.
``PV-02`` e-mail addresses, except ``noreply@anthropic.com`` and addresses at
          ``example.com`` / ``example.org`` (the reserved documentation domains).
``PV-03`` terms from a *private* wordlist: a file named by the environment
          variable ``PORTFOLIO_PRIVATE_WORDLIST``, one term per line, ``#``
          comments allowed.  The list is never committed.  Findings name the
          term's line number in that file, never the term, because CI logs of a
          public repository are public too.
``PV-04`` benchmark and dataset markers that must not be published (see the
          deny list below).  Whole-word, case-insensitive.

Design notes
============

* **Fail closed.**  If ``PORTFOLIO_PRIVATE_WORDLIST`` is set but unreadable, the
  lint exits 2 instead of quietly skipping the check.  An unreadable file must
  not look like a clean run.  Unset means "this machine has no private list" and
  is reported, not failed, so the lint still works for contributors.
* **Text only.**  Files with a NUL byte or that are not UTF-8 are skipped (images,
  fonts), and files over 5 MB are skipped; neither can be a published page.
* **No following symlinks.**  A symlink could point outside the tree being
  checked; directories are walked with ``followlinks=False`` and symlinked files
  are skipped.
* **Escape hatch.**  A line containing ``privacy-lint: allow`` is not checked, for
  the rare documentation line that must show a path.  It is visible in review.

Usage::

    python3 -I code/scripts/portfolio_privacy_lint.py PATH [PATH ...]

Exit status: 0 clean, 1 findings, 2 usage or configuration error.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from dataclasses import dataclass
from pathlib import Path

WORDLIST_ENV = "PORTFOLIO_PRIVATE_WORDLIST"
ALLOW_MARKER = "privacy-lint: allow"
MAX_BYTES = 5 * 1024 * 1024
SKIP_DIRS = frozenset({".git", "node_modules"})

# Home paths.  The name must be at least one path-safe character so a bare
# "/Users/" in prose (e.g. "the /Users/ directory") is not flagged on its own.
HOME_PATH_RE = re.compile(
    r"(?:/Users/[^\s/\\\"'`<>:]+|/home/[^\s/\\\"'`<>:]+|[A-Za-z]:[\\/]+Users[\\/]+[^\s/\\\"'`<>:]+)"
)

# E-mail addresses.  The domain must end in an alphabetic top-level label of two
# or more letters, as every real e-mail domain does.  Without that rule a
# package version spec such as "name@1.2.3" or "pkg@v2.0.1" (npm, Go modules and
# lock files all use them) reads as an address and fails the lint.
EMAIL_RE = re.compile(
    r"[A-Za-z0-9._%+\-]+@((?:[A-Za-z0-9\-]+\.)+[A-Za-z]{2,})(?![A-Za-z0-9\-])"
)
ALLOWED_EMAILS = frozenset({"noreply@anthropic.com"})
ALLOWED_EMAIL_DOMAINS = frozenset({"example.com", "example.org"})

# Benchmark/dataset markers whose items must not be republished (PF00 PF-059).
# The apostrophe in the first one is matched as straight or typographic.
DENY_TERMS = (
    "Humanity['\u2019]s Last Exam",
    "HLE",
    "MedQA",
    "SimpleQA",
    "TruthfulQA",
)
DENY_RE = re.compile(r"(?<!\w)(?:" + "|".join(DENY_TERMS) + r")(?!\w)", re.IGNORECASE)


@dataclass(frozen=True)
class Finding:
    file: str
    line: int
    rule: str
    message: str

    def __str__(self) -> str:
        return f"{self.file}:{self.line}: [{self.rule}] {self.message}"


def load_wordlist(path: str) -> list[tuple[int, re.Pattern[str]]]:
    """Parse a private wordlist into ``(line_number, compiled_pattern)`` pairs.

    Each term is matched whole-word and case-insensitively, and is escaped so a
    term such as ``a.b`` is literal, not a regex.  Raises ``OSError`` or
    ``UnicodeDecodeError`` if the file cannot be read; the caller fails closed.
    """
    terms = []
    text = Path(path).read_text(encoding="utf-8")
    for number, raw in enumerate(text.splitlines(), start=1):
        term = raw.strip()
        if not term or term.startswith("#"):
            continue
        terms.append((number, re.compile(r"(?<!\w)" + re.escape(term) + r"(?!\w)", re.IGNORECASE)))
    return terms


def email_allowed(address: str, domain: str) -> bool:
    domain = domain.lower()
    return address.lower() in ALLOWED_EMAILS or any(
        domain == d or domain.endswith("." + d) for d in ALLOWED_EMAIL_DOMAINS
    )


def scan_text(
    name: str, text: str, wordlist: list[tuple[int, re.Pattern[str]]] | None = None
) -> list[Finding]:
    """Findings for one file's text.  ``name`` only labels the findings."""
    wordlist = wordlist or []
    out: list[Finding] = []
    for number, line in enumerate(text.splitlines(), start=1):
        if ALLOW_MARKER in line:
            continue
        for m in HOME_PATH_RE.finditer(line):
            out.append(Finding(name, number, "PV-01", f"absolute home path {m.group(0)!r}"))
        for m in EMAIL_RE.finditer(line):
            if not email_allowed(m.group(0), m.group(1)):
                out.append(Finding(name, number, "PV-02", f"e-mail address {m.group(0)!r}"))
        for term_line, pattern in wordlist:
            if pattern.search(line):
                out.append(
                    Finding(name, number, "PV-03", f"private wordlist term (list line {term_line})")
                )
        for m in DENY_RE.finditer(line):
            out.append(
                Finding(name, number, "PV-04", f"unpublishable benchmark marker {m.group(0)!r}")
            )
    return out


def read_text_file(path: Path) -> str | None:
    """File text, or None when it should be skipped (symlink, big, binary, non-UTF-8)."""
    if path.is_symlink():
        return None
    try:
        if path.stat().st_size > MAX_BYTES:
            return None
        data = path.read_bytes()
    except OSError:
        return None
    if b"\0" in data:
        return None
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


def iter_files(roots: list[Path]):
    """Yield files under each root, in sorted order, without following symlinks."""
    for root in roots:
        if root.is_dir() and not root.is_symlink():
            for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
                dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
                for fn in sorted(filenames):
                    yield Path(dirpath) / fn
        else:
            yield root


def lint_paths(
    roots: list[Path], wordlist: list[tuple[int, re.Pattern[str]]] | None = None
) -> tuple[list[Finding], int]:
    """Scan ``roots``; return ``(findings, files_scanned)``."""
    findings: list[Finding] = []
    scanned = 0
    for path in iter_files(roots):
        text = read_text_file(path)
        if text is None:
            continue
        scanned += 1
        findings.extend(scan_text(str(path), text, wordlist))
    return findings, scanned


def main(argv: list[str] | None = None, environ: dict[str, str] | None = None) -> int:
    environ = os.environ if environ is None else environ
    ap = argparse.ArgumentParser(description="Refuse private data in published content.")
    ap.add_argument("paths", nargs="+", help="files or directories to scan")
    args = ap.parse_args(argv)

    roots = [Path(p) for p in args.paths]
    missing = [str(r) for r in roots if not r.exists()]
    if missing:
        print(f"portfolio_privacy_lint: no such path: {', '.join(missing)}", file=sys.stderr)
        return 2

    wordlist = None
    list_path = environ.get(WORDLIST_ENV)
    if list_path:
        try:
            wordlist = load_wordlist(list_path)
        except (OSError, UnicodeDecodeError):
            # Deliberately does not echo the path: it may itself be private.
            print(f"portfolio_privacy_lint: cannot read ${WORDLIST_ENV}", file=sys.stderr)
            return 2

    findings, scanned = lint_paths(roots, wordlist)
    for f in findings:
        print(f, file=sys.stderr)
    if findings:
        return 1
    note = "" if wordlist is not None else f" (private wordlist not checked: ${WORDLIST_ENV} unset)"
    print(f"portfolio_privacy_lint: ok ({scanned} file(s)){note}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
