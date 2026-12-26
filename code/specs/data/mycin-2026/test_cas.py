#!/usr/bin/env python3
"""test_cas.py - guard the MYCIN-2026 CAS: deterministic build + importable + decides.

Run:  python3 test_cas.py     (exit 0 = pass). CI runs the same.

Three checks:
  1. `cas_build.py --check` - the committed cas/objects/* match a fresh build
     (the content-addressed store is reproducible from lib/ + grounding/).
  2. Every object is importable: a case that `import`s the content-addressed root
     object pulls the whole grounded graph through the M3 import resolver.
  3. The grounded rulebook discriminates: a bacterial CSF picture -> bacterial
     leads; a viral picture -> viral leads. (Requires the adj-lang-cli binary; the
     decide check is skipped with a clear message if it is not built.)
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parents[3]  # .../coding-adventures

# A CAS hash is exactly 16 lowercase hex chars (sha256[:16]). Validate any hash
# read from the registry BEFORE it becomes a filesystem path or `.adj` content,
# so a tampered registry can't path-traverse or inject adj-lang statements.
HASH_RE = re.compile(r"\A[0-9a-f]{16}\Z")


def find_cli() -> Path | None:
    p = shutil.which("adj-lang-cli")
    if p:
        return Path(p)
    for prof in ("debug", "release"):
        cand = REPO / "code/packages/rust/target" / prof / "adj-lang-cli"
        if cand.exists():
            return cand
    return None


def check_build() -> None:
    r = subprocess.run([sys.executable, str(ROOT / "cas_build.py"), "--check"],
                       capture_output=True, text=True)
    assert r.returncode == 0, f"cas_build --check failed:\n{r.stdout}\n{r.stderr}"
    print("  [1/3] CAS is deterministic (--check passed)")


def check_trust_is_never_lost() -> None:
    """A label the write gate cannot read is an error, not "unattributed", and
    a comment or a citation string cannot supply one."""
    sys.path.insert(0, str(ROOT))
    import cas_build

    head = "prior 0.1 for x\n  "
    for text, tier in (
        ("@trust(inferred)", "inferred"),
        ("@trust (secondary)", "secondary"),
        ("% @trust(authoritative)\n  @trust(inferred)", "inferred"),
        ('source "@trust(secondary) % trust" @trust(inferred)', "inferred"),
        ("@multi_society", "multi_society"),
        ('@ multi_society ( "true" )', "multi_society"),
        ("@multi_society @trust(inferred)", "inferred"),
        ('source "@multi_society"  % @multi_society', "unattributed"),
        ("@multi_society_note(x)", "unattributed"),
        ("@multi_society :: other", "unattributed"),
        ("@multi_society % why\n  ::other", "unattributed"),
        ('source "s"\n% more\ninteracts 2 when a(b) and d(e) for x\n  @multi_society',
         "unattributed"),
        ("contributes 2 from score >= 5 to y(f(g(h)))\n  @multi_society", None),
        ('source "on the\n  prior probability" @trust(inferred)', "inferred"),
        ("@trust(inferred)\nrelate r(a, b)\n  @trust(authoritative)", "inferred"),
        ('cites "a" locator "b" quote "c" at 0 snapshot "d" @trust(empirical)',
         "empirical"),
    ):
        if tier is None:  # an evidence form the manifest cannot name is refused
            try:
                cas_build.parse_clauses(head + text + "\n")
            except ValueError:
                continue
            raise AssertionError(f"{text!r} was left out silently")
        found = cas_build.parse_clauses(head + text + "\n")[0]["declared_trust"]
        assert found == tier, (text, found)
    # tokens are never glued into a name that was not written
    for text in ("contributes 2 from a b(c) to y", "contributes 2 from a(lo w) to y",
                 "prior 0.1 for x(a b)", "prior 0.1 for x(a @trust(secondary))"):
        try:
            cas_build.parse_clauses(text + "\n")
        except ValueError:
            continue
        raise AssertionError(f"{text!r} was read silently")
    # a lone "\r" does not end a comment in a library file either
    with tempfile.TemporaryDirectory() as directory:
        lib = Path(directory) / "x.adj"
        lib.write_bytes(b"prior 0.1 for x\n  % note\r@trust(authoritative)\n")
        seen = []

        def record(src: str) -> list:
            seen.append(src)
            raise LookupError("read enough")

        try:
            cas_build.build(check=True, lib=Path(directory), parse=record)
        except LookupError:
            pass
        assert seen and "\r@trust" in seen[0], seen
    # a CRLF library passes `--check` straight after a build
    with tempfile.TemporaryDirectory() as directory:
        lib, cas = Path(directory) / "lib", Path(directory) / "cas"
        lib.mkdir()
        (lib / "x.adj").write_bytes(b"prior 0.1 for x\r\n  @trust(inferred)\r\n")
        with contextlib.redirect_stdout(io.StringIO()):
            assert cas_build.build(lib=lib, cas=cas) == 0
            assert cas_build.build(check=True, lib=lib, cas=cas) == 0
    # an import the rewrite would miss is refused, not dropped
    assert cas_build.lib_deps('% import "x.adj"\r\nimport "a.adj"\r\n') == ["a.adj"]
    for text in ('import "a.adj"\rprior 0.2 for g\r', 'import "a.adj" % why\n',
                 'import "a.adj" import "b.adj"\n', '% c\n1import "a.adj"\n'):
        try:
            cas_build.lib_deps(text)
        except ValueError:
            continue
        raise AssertionError(f"{text!r} lost an import")
    both = cas_build.parse_clauses(
        "rulebook m { prior 0.1 for covid19 @trust(inferred) "
        "contributes 2 from a2(b) to covid19 }\n")
    assert [(c["key"], c["declared_trust"]) for c in both] == [
        ("covid19::prior", "inferred"), ("covid19::a2(b)", "unattributed")], both
    for text in (
        "trust inferred",
        "trust\n  inferred",
        'source "a\nb" trust authoritative',
        '@trust("authoritative")',
        "@trust",
        "@trust(consensus)",
        "@trust(inferred) @trust(authoritative)",
        "@trust(inferred)\n  % why\n  @trust(inferred)",
        '@multi_society("false")',
        "@trust(multi_society)",
        "@multi_society(f(x))",
        "@multi_society(",
        'sauce "s" @trust(inferred)',
    ):
        try:
            cas_build.parse_clauses(head + text + "\n")
        except ValueError:
            continue
        raise AssertionError(f"{text!r} was read silently")


def decide(cli: Path, program: Path) -> dict:
    r = subprocess.run([str(cli), str(program)], capture_output=True, text=True)
    assert r.returncode == 0, f"adj-lang-cli exited {r.returncode}: {r.stderr}\n{r.stdout}"
    return json.loads(r.stdout)


def check_importable_and_decides(cli: Path) -> None:
    registry = json.loads((ROOT / "cas" / "registry.json").read_text())
    root_hash = registry["root"]
    assert root_hash and HASH_RE.match(root_hash), f"registry root not a valid hash: {root_hash!r}"
    assert (ROOT / "cas" / "objects" / f"{root_hash}.adj").exists()

    # A case must sit at cas/ level (its sandbox root) so `import "objects/<hash>.adj"`
    # stays in-sandbox - objects/ is a reachable subdir, no `../` escape.
    cas = ROOT / "cas"
    bacterial = cas / f"_test_bacterial_{os.getpid()}.adj"
    viral = cas / f"_test_viral_{os.getpid()}.adj"
    try:
        bacterial.write_text(
            f'import "objects/{root_hash}.adj"\n'
            "observe csf_gram_stain(positive)\n"
            "observe csf_neutrophilic_pleocytosis(high)\n"
            "observe csf_glucose(low)\n")
        viral.write_text(
            f'import "objects/{root_hash}.adj"\n'
            "observe csf_lymphocytic_pleocytosis(high)\n"
            "observe csf_glucose(normal)\n"
            "observe enteroviral_pcr(positive)\n")

        db = decide(cli, bacterial)
        assert db.get("decision", {}).get("leader") == "bacterial_meningitis", db
        print(f"  [2/3] case imports objects/{root_hash}.adj -> graph resolves")
        dv = decide(cli, viral)
        assert dv.get("decision", {}).get("leader") == "viral_meningitis", dv
        print("  [3/3] grounded rulebook discriminates (bacterial->bacterial, viral->viral)")
    finally:
        bacterial.unlink(missing_ok=True)
        viral.unlink(missing_ok=True)


def main() -> int:
    check_trust_is_never_lost()
    print("test_cas: guarding the MYCIN-2026 content-addressed library store")
    check_build()
    cli = find_cli()
    if cli is None:
        print("  [2-3/3] SKIPPED: adj-lang-cli not built "
              "(run `cargo build -p adj-lang-cli`). Build check still passed.")
        return 0
    check_importable_and_decides(cli)
    print("test_cas: PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
