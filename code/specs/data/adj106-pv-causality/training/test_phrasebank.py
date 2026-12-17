"""test_phrasebank.py -- the owner's rule, enforced: no training text without a mined source.

(run: ``python3 -m pytest -q`` in this directory)

THE RULE (2026-12-16): every natural-language sentence or phrase in a training set comes from licensed real
text, an open-weights model whose licence permits training on its outputs, or the repo owner.  Claude-written
prose must not become training text.  Sentences quoted *in this test file* are test inputs for the
classifiers; they are not training data and appear in no tier.

What is checked:

1. every bank row carries provenance (corpus, document, licence, byte span, sentence sha256, method);
2. for the corpora committed in this repo (PHEE, the real tier) the sentence hash is **re-derived** from the source bytes;
3. no benchmark PMCID and no NC/ND licence appears among the sources; the exclusion counts are logged;
4. the two classifiers still agree with every item label (cue grammar re-run on the stored pattern);
5. **the provenance scan**: every training-tier file in ``data/`` is walked, and every byte of every template
   record must belong either to a bank unit that exists in the bank (and re-renders to exactly those bytes unless
   a logged noise operation edited it), or to an enumerated glue string (a space or a newline or a full stop).
   This file's scan is a second, simpler route; the fail-closed one that replays edits, fills and labels is
   ``verify_dataset.scan_template_record`` (negative controls in ``test_attribution.py``), and it is run here on
   every record of every file too;
6. no tier named ``claude_synth``, no ``cs-`` ids, no renderer other than the two local open-weights teachers.
"""

from __future__ import annotations

import gzip
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "llm_synth"))
sys.path.insert(0, str(HERE.parent / "rulebook"))

import ls_checks  # noqa: E402
import pytest  # noqa: E402
import templates as T  # noqa: E402
import verify_dataset as V  # noqa: E402
from common import sha256_hex  # noqa: E402
from llm import ALLOWED_RENDERERS  # noqa: E402
from phrasebank import cues  # noqa: E402
from phrasebank.bank import MIN_BANK, Bank  # noqa: E402
from phrasebank.mine import load_exclusions  # noqa: E402
from render import TOKEN  # noqa: E402

DATA = HERE / "data"
BANK = Bank.load()
ALLOWED_TIERS = {"phee", "template", "real_naranjo", "llm_synth", "real_silver"}
LICENCE_OK = re.compile(r"^(?:MIT|CC BY|CC BY-SA|CC BY/CC BY-SA.*)$")


def read(path: Path):
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh]


def all_rows():
    return [*BANK.item_rows, *BANK.structural, *BANK.traps, *BANK.distractors]


# ---- 1. provenance on every row ---------------------------------------------------------------
def test_every_bank_row_has_complete_provenance():
    for r in all_rows():
        s = r["source"]
        assert r["id"].startswith("pb-") and r["method"]
        assert s["corpus"] in {"phee", "real_naranjo", "epmc", "multicare"}
        assert LICENCE_OK.match(s["licence"]), s
        assert s["doc_id"] and re.fullmatch(r"[0-9a-f]{64}", s["sentence_sha256"])
        assert 0 <= s["byte_start"] < s["byte_end"]
    for r in [*BANK.value_rows, *BANK.pairs, *BANK.headers, *BANK.abbreviations]:
        assert r["id"] and r["method"] and (r.get("sources") or r.get("source"))


def test_licences_are_cc_by_or_by_sa_or_mit_only():
    for r in all_rows():
        assert not re.search(r"\b(?:NC|ND)\b|NonCommercial|NoDerivatives", r["source"]["licence"], re.I)


# ---- 2. re-derive the sentence hash from the committed source bytes ------------------------------
def test_phee_and_real_tier_sentence_hashes_rederive_from_source_bytes():
    phee = {r["id"]: r for r in read(DATA / "phee_train.jsonl.gz")}
    real = {r["provenance"]["pmcid"]: r for r in read(DATA / "real_naranjo.jsonl.gz")}
    checked = 0
    for r in all_rows():
        s = r["source"]
        if s["corpus"] == "phee":
            raw = phee[s["doc_id"]]["text"].encode()
            assert phee[s["doc_id"]]["split"] == "train"
        elif s["corpus"] == "real_naranjo":
            raw = real[s["doc_id"]]["text"].encode()
            assert real[s["doc_id"]]["split"] == "train"
        else:
            continue
        assert sha256_hex(raw[s["byte_start"]:s["byte_end"]]) == s["sentence_sha256"], r["id"]
        checked += 1
    assert checked > 100


# ---- 3. exclusions ----------------------------------------------------------------------------
def test_no_benchmark_pmcid_among_the_sources_and_counts_are_logged():
    excl = load_exclusions()
    banned = excl["adj106"] | excl["adj105"]
    assert len(excl["adj106"]) >= 100 and len(excl["adj105"]) >= 50
    for r in all_rows():
        assert r["source"]["doc_id"] not in banned and r["source"].get("doc_id", "").split("_")[0] not in banned
    for v in BANK.pairs:
        assert v["source"]["doc_id"] not in banned
    log = json.loads((DATA / "phrasebank" / "stats.json").read_text())["log"]
    assert any("excluded" in k or "not_train_split" in k for k in log)
    assert log["phee:records"] == 2897


def test_only_train_split_documents_are_mined():
    for r in all_rows():
        s = r["source"]
        if s["corpus"] in ("real_naranjo", "epmc"):
            h = int(sha256_hex(f"adj106-split:{s['doc_id']}".encode())[:8], 16) % 100
            assert h >= 30, s  # the real tier's split rule: < 15 test, < 30 validation
        if s["corpus"] == "multicare":
            assert s["doc_id"].startswith("PMC")


# ---- 4. the classifiers still agree with every stored label ---------------------------------------
def _neutral(pattern: str) -> str:
    return TOKEN.sub(lambda m: "the drug" if m.group(1) in ("DRUG", "CDRUG") else "the reaction", pattern)


def test_cue_grammar_and_second_classifier_agree_with_every_item_pattern():
    n = 0
    for r in BANK.item_rows:
        s = _neutral(r["pattern"])
        hits, _ = cues.classify(s)
        got = {p: v for p, v, _ in hits}
        assert got.get(r["predicate"]) == r["value"] or r["table_corroborated"] or "{" in r["pattern"], (r["id"], s, hits)
        b, _ = ls_checks.classify_item(r["predicate"], s)
        assert b == r["value"] or "{" in r["pattern"], (r["id"], s, b)
        n += 1
    assert n >= 100


@pytest.mark.parametrize("sentence,pred,value", [  # test inputs only; these sentences are in no tier
    ("The eruption cleared within a week of stopping the medication.", "dechallenge", "positive"),
    ("The eruption did not improve after the medication was withdrawn.", "dechallenge", "negative"),
    ("The symptoms returned when the medication was restarted.", "rechallenge", "positive"),
    ("No recurrence was seen when the medication was restarted.", "rechallenge", "negative"),
    ("Rechallenge was not performed.", "rechallenge", "not_done"),
    ("No other cause was found.", "alternative_causes", "absent"),
    ("Infection could not be ruled out.", "alternative_causes", "present"),
])
def test_cue_grammar_cases(sentence, pred, value):
    assert {p: v for p, v, _ in cues.classify(sentence)[0]}.get(pred) == value


def test_generic_discussion_is_refused_and_two_items_in_one_sentence_are_two_labels():
    assert cues.classify("Patients usually improve after stopping the drug.")[0] == []
    hits = {p for p, _, _ in cues.classify("The rash resolved after stopping the drug and recurred on rechallenge.")[0]}
    assert hits == {"dechallenge", "rechallenge"}  # mine.py drops such a sentence ("multi_item")


def test_reason_clause_is_not_an_outcome():
    assert cues.classify("The drug was stopped due to persistent toxicity.")[0] == []


# ---- bank size honesty ---------------------------------------------------------------------------
def test_thin_banks_are_reported_and_never_generated():
    stats = json.loads((DATA / "phrasebank" / "stats.json").read_text())["item_sentences_per_predicate_value"]
    usable = BANK.usable_item_values()
    for key, v in stats.items():
        p, val = key.split("=")
        assert (val in usable.get(p, [])) == (v["total"] >= MIN_BANK), key


# ---- 5. the provenance scan over every training-tier file ----------------------------------------
def _rerender(entry: dict, unit: dict) -> str:
    """Re-derive a unit's text from its bank entry and recorded fills."""
    if unit["kind"] == "header":
        t = entry["text"]
        return t[0].upper() + t[1:]
    fills = iter(unit["fills"])
    out, pos = [], 0
    pat = entry["pattern"]
    for m in TOKEN.finditer(pat):
        out.append(pat[pos:m.start()])
        out.append(next(fills)["text"] if m.group(2) is None else m.group(2))
        pos = m.end()
    out.append(pat[pos:])
    return "".join(out)


def _norm(s: str) -> str:
    """Compare up to the mechanical edits that are logged in ``flags`` (capital, a/an form, final full stop)."""
    s = re.sub(r"\b[Aa]n?\b", "a", s).rstrip(".").lower()
    return s


def scan_template_record(r: dict) -> list[str]:
    bad = []
    raw = r["text"].encode("utf-8")
    cover = bytearray(len(raw))
    prov = r["provenance"]
    for u in prov["units"]:
        entry = BANK.by_id.get(u["bank_id"])
        if entry is None:
            bad.append(f"unit_not_in_bank:{u['bank_id']}")
            continue
        a, b = u["byte_start"], u["byte_end"]
        for i in range(a, b):
            cover[i] = 1
        if not u["flags"].get("edited"):
            if _norm(_rerender(entry, u)) != _norm(raw[a:b].decode()):
                bad.append(f"unit_text_differs_from_bank:{u['bank_id']}")
        for f in u["fills"]:  # every fill names a bank row (no "cdrug" / "sex-word" placeholders any more)
            if f["value_id"] not in BANK.by_id:
                bad.append(f"fill_not_in_bank:{f['value_id']}")
    for a, b, t in prov["glue"]:
        if t not in T.GLUE_STRINGS or raw[a:b].decode() != t:
            bad.append(f"glue_not_listed:{t!r}")
        for i in range(a, b):
            cover[i] = 1
    if not all(cover):
        bad.append("uncovered_bytes")
    return bad


def test_provenance_scan_every_training_tier_file():
    files = sorted(DATA.glob("*.jsonl.gz"))
    assert {f.name for f in files} >= {"template.jsonl.gz", "phee_train.jsonl.gz", "real_naranjo.jsonl.gz"}
    problems = []
    n_template = 0
    for f in files:
        for r in read(f):
            if r["tier"] not in ALLOWED_TIERS:
                problems.append((r["id"], "tier"))
            if r["id"].startswith("cs-"):
                problems.append((r["id"], "claude_synth_id"))
            problems += [(r["id"], p) for p in V.check_record(r, None)[0]]
            if r["tier"] == "template":
                n_template += 1
                problems += [(r["id"], p) for p in scan_template_record(r)]
            elif r["tier"] == "llm_synth":
                if r["provenance"].get("renderer_model") not in ALLOWED_RENDERERS:
                    problems.append((r["id"], "renderer_not_a_local_open_weights_model"))
            elif r["tier"] == "phee":
                if r["provenance"].get("licence") != "MIT":
                    problems.append((r["id"], "phee_licence"))
            elif r["tier"] in ("real_naranjo", "real_silver"):
                if not re.search(r"creativecommons.org/licenses/by(?:-sa)?/|Creative Commons Attribution", r["provenance"]["licence_text"], re.I):
                    problems.append((r["id"], "real_licence"))
                if r["tier"] == "real_silver" and r["provenance"]["llm"]["licence"] != "Apache-2.0":
                    problems.append((r["id"], "silver_pointer_model_licence"))
    assert n_template >= 1000
    assert not problems, problems[:10]


def test_scan_detects_unattributed_text():
    """Negative controls for the scanner itself: a stray word, an unlisted glue string, an unknown bank id."""
    r = next(x for x in read(DATA / "template.jsonl.gz") if not any(u["flags"].get("edited") for u in x["provenance"]["units"]))
    assert scan_template_record(r) == []
    bad = json.loads(json.dumps(r))
    bad["text"] = bad["text"] + " Plus one sentence nobody mined."
    assert "uncovered_bytes" in scan_template_record(bad)
    bad2 = json.loads(json.dumps(r))
    if bad2["provenance"]["glue"]:
        bad2["provenance"]["glue"][0][2] = "; and "
        assert any(p.startswith("glue_not_listed") for p in scan_template_record(bad2))
    bad3 = json.loads(json.dumps(r))
    bad3["provenance"]["units"][0]["bank_id"] = "pb-000000000000"
    assert any(p.startswith("unit_not_in_bank") for p in scan_template_record(bad3))
    bad4 = json.loads(json.dumps(r))
    u = bad4["provenance"]["units"][0]
    bad4["text"] = bad4["text"][:u["byte_start"]] + "Q" + bad4["text"][u["byte_start"] + 1:]
    assert any(p.startswith("unit_text_differs") for p in scan_template_record(bad4))


def test_glue_is_whitespace_and_a_full_stop_only():
    assert all(re.fullmatch(r"[ \n.]", g) for g in T.GLUE_STRINGS)


# ---- 6. Claude is nowhere in the training tiers ------------------------------------------------------
def test_renderer_registry_is_local_open_weights_only():
    assert len(ALLOWED_RENDERERS) == 2
    for rid in ALLOWED_RENDERERS:
        assert "claude" not in rid.lower() and "anthropic" not in rid.lower()
    assert {"Apache-2.0", "MIT"} == {t.licence for t in __import__("llm").TEACHERS.values()}


def test_llm_synth_rejects_a_cloud_renderer_string():
    rec = {"id": "ls-1-00000", "tier": "llm_synth", "provenance": {"spec_id": "ls-1-00000", "renderer_model": "claude-sonnet-5-5"},
           "meta": {}}
    assert "provenance_renderer_model" in ls_checks.record_problems(rec)


def test_no_data_file_or_id_mentions_claude_synth():
    for f in DATA.glob("*.jsonl.gz"):
        with gzip.open(f, "rt", encoding="utf-8") as fh:
            blob = fh.read()
        assert "claude_synth" not in blob and '"cs-' not in blob
