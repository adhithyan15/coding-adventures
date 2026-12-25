#!/usr/bin/env python3
"""test_pharm_recall.py — the ADJ-only pharmacology recall library (MYCIN-2026 PHARM).

The second recall domain shipped as a pure ADJ artifact (after MICRO): `pharm-edges.adj`
is the SOLE source of truth — facts + byte-provenance inline, no Python gate, no JSON,
no manifest. This test pins the property that matters: the native adj-lang engine, given
a query .adj that only `import`s the library and asks binding queries
(`pharm-recall.query.adj` — the shape an LLM produces), returns the correct binding for
every grounded edge, each carrying an AUTHORITATIVE citation with a real source span +
locator. Knowledge lives in ADJ; the engine answers.

If the native CLI isn't built (a Python-only CI lane), the engine-backed checks skip —
the file-shape checks (every clause grounded, no authored-debt) still run.

Run:  python3 test_pharm_recall.py
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ADJ = HERE / "pharm-edges.adj"
QUERY = HERE / "pharm-recall.query.adj"
CLI = HERE.parents[3] / "packages" / "rust" / "target" / "debug" / "adj-lang-cli"

# The full grounded edge set (subject, relation, expected binding). Mirrors
# pharm-edges.adj; a divergence here or there fails the test.
EXPECTED = [
    ("metformin", "drug_class", "biguanide"),
    ("lisinopril", "drug_class", "ace_inhibitor"),
    ("naloxone", "drug_class", "opioid_antagonist"),
    ("flumazenil", "drug_class", "benzodiazepine_antagonist"),
    ("warfarin", "mechanism", "inhibits_vitamin_k_dependent_clotting_factor_synthesis"),
    ("acetaminophen", "adverse_effect", "hepatic_necrosis"),
    ("acetaminophen_poisoning", "antidote_for", "acetylcysteine"),
    ("opioid_toxicity", "antidote_for", "naloxone"),
    ("benzodiazepine_overdose", "antidote_for", "flumazenil"),
    ("heparin_overdose", "antidote_for", "protamine"),   # expand (NBK547753)
    ("digoxin_toxicity", "antidote_for", "digoxin_immune_fab"),   # expand (NBK556101)
    ("warfarin_toxicity", "antidote_for", "vitamin_k"),           # expand (NBK557622)
    ("organophosphate_poisoning", "antidote_for", "atropine"),    # expand (NBK470430)
    ("toxic_alcohol_poisoning", "antidote_for", "fomepizole"),    # expand (NBK482121)
    ("cyanide_poisoning", "antidote_for", "hydroxocobalamin"),    # expand (NBK557632)
    ("methotrexate_toxicity", "antidote_for", "leucovorin"),      # expand (NBK553114)
    ("iron_toxicity", "antidote_for", "deferoxamine"),            # expand (NBK459224)
    ("beta_blocker_overdose", "antidote_for", "glucagon"),        # expand (NBK448097)
    ("methemoglobinemia", "antidote_for", "methylene_blue"),      # expand (NBK557593)
    ("lead_poisoning", "antidote_for", "succimer"),               # expand (NBK541097)
    ("copper_toxicity", "antidote_for", "penicillamine"),         # expand (NBK513316)
    ("dabigatran_toxicity", "antidote_for", "idarucizumab"),      # expand (NBK560651)
    ("arsenic_poisoning", "antidote_for", "dimercaprol"),         # expand (NBK549804)
    ("isoniazid_toxicity", "antidote_for", "pyridoxine"),         # expand (NBK557436)
    ("rocuronium_toxicity", "antidote_for", "sugammadex"),        # expand (NBK470263)
    # --- BATCH: drug-class table + mechanisms + dantrolene ---
    ("omeprazole", "drug_class", "proton_pump_inhibitor"),        # expand (NBK539786)
    ("losartan", "drug_class", "angiotensin_receptor_blocker"),   # expand (NBK526065)
    ("furosemide", "drug_class", "loop_diuretic"),                # expand (NBK499921)
    ("hydrochlorothiazide", "drug_class", "thiazide_type_diuretic"),  # expand (NBK430766)
    ("ciprofloxacin", "drug_class", "fluoroquinolone"),           # expand (NBK535454)
    ("azithromycin", "drug_class", "macrolide"),                  # expand (NBK557766)
    ("vancomycin", "drug_class", "glycopeptide"),                 # expand (NBK459263)
    ("albuterol", "drug_class", "short_acting_beta_2_agonist"),   # expand (NBK559069)
    ("atorvastatin", "mechanism", "inhibits_hmg_coa_reductase"),  # expand (NBK430779)
    ("aspirin", "mechanism", "cyclooxygenase_inhibition"),        # expand (NBK519032)
    ("malignant_hyperthermia", "antidote_for", "dantrolene"),     # expand (NBK535398)
]
VAR = {"drug_class": "Class", "mechanism": "MOA", "adverse_effect": "Effect",
       "antidote_for": "Antidote"}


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
    assert "@trust(secondary)" not in text, "PHARM ships no authored-debt; ground or omit"
    assert "[FLAG:" not in text
    relate_count = text.count("    relate ")
    assert text.count("@trust(authoritative)") == relate_count == len(EXPECTED)
    assert text.count('\n        locator "') == relate_count
    assert text.count('\n        source "') == relate_count
    # No sibling generator / JSON / manifest for this domain (ADJ-only).
    assert not (HERE / "pharm_edge_ground.py").exists()
    assert not (HERE / "pharm-edge-grounding.json").exists()
    assert not (HERE / "pharm-edge-manifest.json").exists()


# ---- 2. the engine resolves every grounded edge with an authoritative citation ----

def test_engine_resolves_every_edge_with_authoritative_citation() -> None:
    if not _cli_available():
        return
    result = _run(QUERY)
    by_query = {r["query"]: r for r in result["recall"]}
    for subj, rel, expected in EXPECTED:
        q = f"{rel}({subj}, {VAR[rel]})"
        r = by_query.get(q) or _one(rel, subj, VAR[rel])
        assert r is not None and not r["abstained"], f"{q} abstained — edge missing?"
        ans = r["answers"][0]
        assert ans["bindings"][VAR[rel]] == expected, f"{q} -> {ans['bindings']}"
        cite = ans["citations"][0]
        assert cite["annotations"]["trust"] == "authoritative", f"{q} citation not authoritative"
        assert cite["source"], f"{q} citation has no source span"
        assert cite["locator"].startswith("https://www.ncbi.nlm.nih.gov/"), cite["locator"]


def _one(rel: str, subj: str, varname: str) -> dict | None:
    """Resolve a single edge by writing a throwaway one-line query .adj in this dir
    (so the relative `import "pharm-edges.adj"` resolves) and running the engine."""
    import os
    import tempfile
    fd, path = tempfile.mkstemp(suffix=".adj", prefix=".pharm_q_", dir=HERE)
    try:
        with os.fdopen(fd, "w") as fh:
            fh.write(f'import "pharm-edges.adj"\n? {rel}({subj}, ${varname})\n')
        res = _run(Path(path))
        return res["recall"][0] if res["recall"] else None
    finally:
        os.unlink(path)


# ---- 3. an off-vocabulary subject abstains, never fabricates ----------------------

def test_unknown_drug_abstains() -> None:
    if not _cli_available():
        return
    r = _one("drug_class", "ibuprofen", "Class")  # not in the library
    assert r is not None and r["abstained"], "an ungrounded drug must abstain"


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
    print(f"\ntest_pharm_recall: {len(tests) - failed}/{len(tests)} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(_run_all())
