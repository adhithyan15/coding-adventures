#!/usr/bin/env python3
"""test_derm_recall.py — the ADJ-only dermatology morphology library (MYCIN-2026 DERM).

The eleventh recall domain shipped as a pure ADJ artifact (seventh Tier-2 organ-system
domain, after RHEUM, ONCO, HISTO, CARDIO, NEURO, GI). `derm-edges.adj` is the SOLE source
of truth — facts + byte-provenance inline, no Python gate, no JSON, no manifest. This test
pins the property that matters: the native adj-lang engine, given a query .adj that only
`import`s the library and asks binding queries (`derm-recall.query.adj` — the shape an LLM
produces), binds the grounded diagnosis for each skin finding, each carrying an
AUTHORITATIVE citation with a real source span + locator. Knowledge lives in ADJ; the
engine answers.

If the native CLI isn't built (a Python-only CI lane), the engine-backed checks skip —
the file-shape checks (every clause grounded, no authored-debt) still run.

Run:  python3 test_derm_recall.py
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ADJ = HERE / "derm-edges.adj"
QUERY = HERE / "derm-recall.query.adj"
CLI = HERE.parents[3] / "packages" / "rust" / "target" / "debug" / "adj-lang-cli"

# Every grounded edge: skin finding -> the diagnosis the library binds for it.
EXPECTED = {
    "target_lesions": "erythema_multiforme",
    "silvery_scales": "psoriasis",
    "umbilicated_papules": "molluscum_contagiosum",
    "herald_patch": "pityriasis_rosea",
    "nikolsky_sign": "pemphigus_vulgaris",   # expand (NBK560860)
    "sandpaper_rash": "scarlet_fever",       # expand (NBK507889)
    "erythema_migrans": "lyme_disease",      # expand (NBK431066)
    # --- BATCH: high-yield dermatology skin findings ---
    "heliotrope_rash": "dermatomyositis",         # expand (NBK562290)
    "gottron_papules": "dermatomyositis",         # expand (NBK562290)
    "shawl_sign": "dermatomyositis",              # expand (NBK562290)
    "cafe_au_lait_macules": "neurofibromatosis_type_1",  # expand (NBK459358)
    "ash_leaf_spots": "tuberous_sclerosis",       # expand (NBK563245)
    "koplik_spots": "measles",                    # expand (NBK549793)
}
REL = "skin_finding_in"
VAR = "Disease"


def _cli_available() -> bool:
    return CLI.exists()


def _run(program: Path) -> dict:
    out = subprocess.run([str(CLI), str(program)], capture_output=True, text=True,
                         cwd=str(HERE), timeout=60)
    assert out.returncode == 0, f"adj-lang-cli failed: {out.stderr}"
    return json.loads(out.stdout)


# ---- 1. the ADJ file is the artifact — every clause grounded, no authored-debt ----

def test_library_is_pure_adj_and_fully_grounded() -> None:
    text = ADJ.read_text()
    assert "@trust(secondary)" not in text, "DERM ships no authored-debt; ground or omit"
    assert "[FLAG:" not in text
    edge_count = len(EXPECTED)  # 7
    assert text.count("    relate ") == edge_count
    assert text.count("@trust(authoritative)") == edge_count
    assert text.count('\n        locator "') == edge_count
    assert text.count('\n        source "') == edge_count
    assert not (HERE / "derm_edge_ground.py").exists()
    assert not (HERE / "derm-edge-grounding.json").exists()
    assert not (HERE / "derm-edge-manifest.json").exists()


# ---- 2. the engine binds each diagnosis, each with an authoritative citation ----

def test_engine_binds_every_diagnosis_with_authoritative_citation() -> None:
    if not _cli_available():
        return
    result = _run(QUERY)
    by_query = {r["query"]: r for r in result["recall"]}
    for finding, disease in EXPECTED.items():
        q = f"{REL}({finding}, {VAR})"
        r = by_query.get(q)
        assert r is not None and not r["abstained"], f"{q} abstained — edge missing?"
        bound = {}
        for a in r["answers"]:
            bound[a["bindings"][VAR]] = (a.get("citations") or [{}])[0]
        assert set(bound) == {disease}, f"{finding}: bound {set(bound)} != {{{disease}}}"
        cite = bound[disease]
        assert cite["annotations"]["trust"] == "authoritative", f"{finding}/{disease} not authoritative"
        assert cite.get("source"), f"{finding}/{disease} has no source span"
        assert cite.get("locator", "").startswith("https://www.ncbi.nlm.nih.gov/")


# ---- 3. an off-vocabulary finding abstains, never fabricates -----------------------

def test_unknown_finding_abstains() -> None:
    if not _cli_available():
        return
    import os
    import tempfile
    fd, path = tempfile.mkstemp(suffix=".adj", prefix=".derm_q_", dir=HERE)
    try:
        with os.fdopen(fd, "w") as fh:
            # malar_rash is not in the library → must abstain
            fh.write(f'import "derm-edges.adj"\n? {REL}(malar_rash, ${VAR})\n')
        res = _run(Path(path))
        r = res["recall"][0] if res["recall"] else None
        assert r is not None and r["abstained"], "an ungrounded finding must abstain"
    finally:
        os.unlink(path)


def _run_all() -> int:
    tests = [v for k, v in sorted(globals().items()) if k.startswith("test_") and callable(v)]
    failed = 0
    for t in tests:
        try:
            t()
            print(f"  PASS  {t.__name__}")
        except AssertionError as exc:
            failed += 1
            print(f"  FAIL  {t.__name__}: {exc}")
    print(f"\ntest_derm_recall: {len(tests) - failed}/{len(tests)} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(_run_all())
