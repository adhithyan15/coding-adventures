"""Tests for the phase-3 arms: the dev-only split guard, strict parsing of model output, quote
verification through the existing gate, prompt rendering and context truncation.

    python -m unittest test_arms          (from this directory)

Tests that need the extractor pipeline (jax) or llama-cpp-python are skipped when those are not
importable; run once in each environment (README 11, arms/reproduce.sh).  No model is loaded and no
test touches a test-split case: the guard tests use synthetic PMCIDs and a synthetic manifest.
"""

from __future__ import annotations

import copy
import hashlib
import importlib.util
import json
import os
import random
import shutil
import sys
import tempfile
import unittest

import devset as D
import llm_arms as L
import parse as PA
import run_arms as R

HAVE_JAX = importlib.util.find_spec("jax") is not None
HAVE_LLAMA = importlib.util.find_spec("llama_cpp") is not None


def synthetic_pmcids(split: str, n: int) -> list[str]:
    """PMCIDs that are not benchmark cases (numbers far above any real PMCID) in a given split."""
    out, i = [], 99_000_000
    while len(out) < n:
        p = f"PMC{i}"
        if D.is_dev(p) == (split == "dev"):
            out.append(p)
        i += 1
    return out


JATS = """<?xml version="1.0"?>
<article><front><article-meta><title-group><article-title>T {i}</article-title></title-group>
<abstract><p>Abstract {i}.</p></abstract></article-meta></front>
<body><sec><title>Case</title><p>A 50-year-old man received drugX {i}. He developed a rash after two days.</p>
<p>The rash resolved after drugX was stopped. Naranjo score was 6.</p></sec></body></article>"""


def make_entry(pmcid: str, i: int, split_label: str) -> tuple[dict, bytes]:
    xml = JATS.format(i=i).encode()
    raw = D.CANON.canonicalize(xml).encode()
    a = raw.find(b"A 50-year-old")
    b = raw.find(b" Naranjo")
    pres = D.CANON.join_ranges(raw, [[a, b]])
    e = dict(pmcid=pmcid, split=split_label, xml_sha256=D.sha256_hex(xml),
             canonical_text_sha256=D.sha256_hex(raw), text_redistributable=True,
             presentation=dict(ranges=[[a, b]], text_sha256=D.sha256_hex(pres.encode())),
             ground_truth=dict(suspect_drug="drugX", adverse_event="rash", naranjo_total=6,
                               naranjo_category="probable"))
    return e, xml


class FakeBench:
    """A temporary manifest with 3 dev and 3 test cases (one test case mislabelled 'dev')."""

    def __init__(self):
        self.dir = tempfile.mkdtemp()
        self.dev = synthetic_pmcids("dev", 3)
        self.test = synthetic_pmcids("test", 3)
        cases, self.xml = [], {}
        for i, p in enumerate(self.dev + self.test):
            label = "dev" if (p in self.dev or p == self.test[0]) else "test"
            e, xml = make_entry(p, i, label)
            cases.append(e)
            self.xml[p] = xml
        with open(D.CANON_PATH, "rb") as fh:
            csha = D.sha256_hex(fh.read())
        self.manifest = dict(canonicalizer=dict(sha256=csha), cases=cases)
        self.path = os.path.join(self.dir, "MANIFEST.json")
        with open(self.path, "w") as fh:
            json.dump(self.manifest, fh)
        self.calls: list[str] = []

    def reader(self, pmcid: str) -> bytes:
        self.calls.append(pmcid)
        return self.xml[pmcid]

    def close(self):
        shutil.rmtree(self.dir)


# ---------------------------------------------------------------------------
# 1. The split guard.
# ---------------------------------------------------------------------------
class SplitGuard(unittest.TestCase):
    def test_rule_matches_the_benchmark_rule(self):
        spec = importlib.util.spec_from_file_location("curate_for_test", os.path.join(D.BENCH, "curate.py"))
        cur = importlib.util.module_from_spec(spec)
        sys.path.insert(0, D.BENCH)               # curate.py imports its sibling canon.py
        try:
            spec.loader.exec_module(cur)
        finally:
            sys.path.remove(D.BENCH)
        for p in synthetic_pmcids("dev", 20) + synthetic_pmcids("test", 20):
            self.assertEqual(D.is_dev(p), cur.split_of(p) == "dev")

    def test_rule_truth_table(self):
        for p in synthetic_pmcids("dev", 10):
            self.assertLess(int(hashlib.sha256(p.encode()).hexdigest()[:8], 16) % 100, 30)
        for p in synthetic_pmcids("test", 10):
            self.assertGreaterEqual(int(hashlib.sha256(p.encode()).hexdigest()[:8], 16) % 100, 30)

    def test_reader_never_called_for_test_cases(self):
        fb = FakeBench()
        try:
            cases = D.load_dev_cases(fb.reader, fb.path)
            self.assertEqual([c.pmcid for c in cases], fb.dev)
            self.assertEqual(fb.calls, fb.dev)                       # test PMCIDs never requested
            self.assertTrue(set(fb.calls).isdisjoint(fb.test))
        finally:
            fb.close()

    def test_mislabelled_test_case_is_dropped_and_not_named(self):
        fb = FakeBench()
        try:
            dev, problems = D.dev_entries(copy.deepcopy(fb.manifest))
            self.assertEqual([e["pmcid"] for e in dev], fb.dev)
            self.assertIn("1_test_case(s)_labelled_dev_were_dropped", problems)
            self.assertFalse(any(t in " ".join(problems) for t in fb.test))
        finally:
            fb.close()

    def test_gold_is_dev_only(self):
        fb = FakeBench()
        try:
            self.assertEqual(sorted(D.load_dev_gold(fb.path)), sorted(fb.dev))
            self.assertEqual(sorted(D.redistributable_dev(fb.path)), sorted(fb.dev))
        finally:
            fb.close()

    def test_asking_for_a_test_case_raises_before_reading(self):
        fb = FakeBench()
        try:
            with self.assertRaises(D.SplitViolation):
                D.load_dev_cases(fb.reader, fb.path, only=[fb.test[1]])
            self.assertEqual(fb.calls, [])
        finally:
            fb.close()

    def test_file_reader_refuses_test_and_traversal(self):
        d = tempfile.mkdtemp()
        try:
            rd = D.xml_dir_reader(d)
            with self.assertRaises(D.SplitViolation):
                rd(synthetic_pmcids("test", 1)[0])
            for bad in ("../PMC1", "PMC1/../../x", "pmc12", "", None):
                with self.assertRaises((ValueError, D.SplitViolation)):
                    rd(bad)
        finally:
            shutil.rmtree(d)

    def test_tampered_bytes_are_refused(self):
        fb = FakeBench()
        try:
            fb.xml[fb.dev[0]] = fb.xml[fb.dev[0]].replace(b"rash", b"hives")
            with self.assertRaises(ValueError):
                D.load_dev_cases(fb.reader, fb.path)
        finally:
            fb.close()

    def test_real_manifest_dev_only(self):
        dev, problems = D.load_manifest_dev()
        self.assertEqual(problems, [])
        self.assertEqual(len(dev), 52)
        self.assertTrue(all(D.is_dev(e["pmcid"]) and e["split"] == "dev" for e in dev))

    def test_case_selection_is_dev_and_deterministic(self):
        cases = [D.DevCase(p, "x", "s", "d", "e") for p in synthetic_pmcids("dev", 12)]
        pilot = R.select(cases, "pilot")
        self.assertEqual(len(pilot), 5)
        self.assertEqual([c.pmcid for c in pilot], [c.pmcid for c in R.select(list(reversed(cases)), "pilot")])
        self.assertEqual([c.pmcid for c in R.select(cases, "subset:8")][:5], [c.pmcid for c in pilot])


# ---------------------------------------------------------------------------
# 2. Strict parsing of untrusted model output.
# ---------------------------------------------------------------------------
TEXT = ("A 61-year-old woman was started on drugX 20 mg daily. Ten days later she developed hepatitis. "
        "DrugX was stopped and her liver enzymes normalised within a month. Viral serologies were negative. "
        "She developed hepatitis. Liver biopsy showed drug-induced injury pattern – eosinophils.")


def good_obj() -> dict:
    o = {"suspect_drug_quote": "was started on drugX 20 mg daily",
         "adverse_event_quote": "Ten days later she developed hepatitis"}
    for k in PA.ITEM_ANSWERS:
        o[k] = {"answer": "not_reported", "quote": ""}
    o["temporal_sequence"] = {"answer": "compatible", "quote": "Ten days later she developed hepatitis."}
    o["dechallenge"] = {"answer": "positive", "quote": "DrugX was stopped and her liver enzymes normalised within a month."}
    o["alternative_causes"] = {"answer": "absent", "quote": "Viral serologies were negative."}
    return o


class StrictParse(unittest.TestCase):
    def test_good(self):
        pr = PA.parse_b(json.dumps(good_obj()))
        self.assertTrue(pr.ok, pr.error)
        facts = PA.to_candidate_facts(pr.data)
        self.assertEqual([f["predicate"] for f in facts][:2], ["drug_mention", "ae_mention"])
        self.assertEqual(len(facts), 5)

    def test_malformed_never_raises_and_never_ok(self):
        g = good_obj()
        bad = [None, b"{}", 3, "", "not json", json.dumps(g)[:-5], "[" * 200_000, "{" * 50_000,
               json.dumps([g]), "x" * (PA.MAX_RAW_CHARS + 1), json.dumps(g) + " trailing",
               '{"a": NaN}', '{"a": Infinity}']
        g2 = copy.deepcopy(g); g2["extra"] = 1; bad.append(json.dumps(g2))                          # noqa: E702
        g2 = copy.deepcopy(g); del g2["rechallenge"]; bad.append(json.dumps(g2))                    # noqa: E702
        g2 = copy.deepcopy(g); g2["dechallenge"]["answer"] = "maybe"; bad.append(json.dumps(g2))    # noqa: E702
        g2 = copy.deepcopy(g); g2["dechallenge"]["answer"] = ["positive"]; bad.append(json.dumps(g2))  # noqa: E702
        g2 = copy.deepcopy(g); g2["dechallenge"]["quote"] = 7; bad.append(json.dumps(g2))          # noqa: E702
        g2 = copy.deepcopy(g); g2["dechallenge"]["quote"] = "q" * 301; bad.append(json.dumps(g2))  # noqa: E702
        g2 = copy.deepcopy(g); g2["dechallenge"]["extra"] = ""; bad.append(json.dumps(g2))         # noqa: E702
        g2 = copy.deepcopy(g); g2["placebo_given"]["quote"] = "x"; bad.append(json.dumps(g2))      # noqa: E702
        g2 = copy.deepcopy(g); g2["dechallenge"]["quote"] = ""; bad.append(json.dumps(g2))         # noqa: E702
        g2 = copy.deepcopy(g); g2["suspect_drug_quote"] = ""; bad.append(json.dumps(g2))           # noqa: E702
        g2 = copy.deepcopy(g); g2["suspect_drug_quote"] = {"x": 1}; bad.append(json.dumps(g2))     # noqa: E702
        g2 = copy.deepcopy(g); g2["temporal_sequence"] = "compatible"; bad.append(json.dumps(g2))  # noqa: E702
        bad.append(json.dumps(g)[:-1] + ', "temporal_sequence": {"answer": "incompatible", "quote": "x"}}')  # duplicate key
        for b in bad:
            pr = PA.parse_b(b)
            self.assertFalse(pr.ok, repr(b)[:80])
            self.assertIsInstance(pr.error, str)

    def test_fuzz_never_raises(self):
        rng = random.Random(106)
        base = json.dumps(good_obj())
        alphabet = '{}[]":,\\ abc01-.eE–\x00'
        for _ in range(3000):
            s = list(base)
            for _ in range(rng.randint(1, 6)):
                i = rng.randrange(len(s))
                op = rng.random()
                if op < 0.4:
                    s[i] = rng.choice(alphabet)
                elif op < 0.7:
                    del s[i]
                else:
                    s.insert(i, rng.choice(alphabet))
            pr = PA.parse_b("".join(s))            # must not raise
            if pr.ok:
                self.assertEqual(set(pr.data), set(PA.B_KEYS))

    def test_decide_a(self):
        lp = {"definite": -3.0, "probable": -0.2, "possible": -2.0, "doubtful": -5.0, "abstain": -9.0}
        d = PA.decide_a(lp)
        self.assertEqual((d["category"], d["abstain"]), ("probable", None))
        self.assertAlmostEqual(sum(d["probs"].values()), 1.0)
        self.assertEqual(PA.decide_a(dict(lp, abstain=0.0))["abstain"], "model_abstained")
        tie = {k: -1.0 for k in PA.A_OPTIONS}
        self.assertEqual(PA.decide_a(tie)["category"], "definite")
        for bad in (None, [], {}, dict(lp, extra=0.0), {k: v for k, v in lp.items() if k != "abstain"},
                    dict(lp, probable=float("nan")), dict(lp, probable=float("inf")), dict(lp, probable=True),
                    dict(lp, probable="0")):
            self.assertEqual(PA.decide_a(bad)["abstain"], "malformed_output")

    def test_schema_matches_parser(self):
        s = PA.schema_b()
        self.assertEqual(list(s["properties"]), list(PA.B_KEYS))
        self.assertEqual(s["required"], list(PA.B_KEYS))
        for k, vals in PA.ITEM_ANSWERS.items():
            nr, ans = s["properties"][k]["anyOf"]
            self.assertEqual(nr["properties"]["quote"], {"const": ""})
            self.assertEqual(sorted(ans["properties"]["answer"]["enum"] + ["not_reported"]), sorted(vals))

    @unittest.skipUnless(HAVE_LLAMA, "llama_cpp not importable")
    def test_schema_compiles_to_grammar(self):
        from llama_cpp import LlamaGrammar
        self.assertIsNotNone(LlamaGrammar.from_json_schema(json.dumps(PA.schema_b()), verbose=False))


# ---------------------------------------------------------------------------
# 3. Quote verification: through the SAME QuoteJsonExtractor + gate + rulebook as every arm.
# ---------------------------------------------------------------------------
@unittest.skipUnless(HAVE_JAX, "pipeline needs jax")
class QuoteVerification(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        import score_dev as S
        cls.S = S

    def case(self, text=TEXT):
        return D.DevCase("PMC0", text, D.sha256_hex(text.encode()), "drugX", "hepatitis")

    def rec(self, obj_or_raw):
        raw = obj_or_raw if isinstance(obj_or_raw, str) else json.dumps(obj_or_raw)
        return {"model": "fake", "provenance": {"model_sha256": "0" * 64}, "output": {"raw": raw}}

    def test_exact_quotes_answer(self):
        d, cite, r = self.S.score_b(self.case(), self.rec(good_obj()))
        self.assertEqual(cite["emitted"], cite["admitted"])
        self.assertEqual(d["score"], 2 + 1 + 2)
        self.assertEqual(d["category"], "probable")
        for f in r["facts"]:
            self.assertEqual(TEXT.encode()[f["byte_start"]:f["byte_end"]], f["quote"].encode())

    def test_paraphrase_case_and_dash_variants_rejected(self):
        o = good_obj()
        o["alternative_causes"]["quote"] = "viral serologies were negative."          # case changed
        o["dechallenge"]["quote"] = "DrugX was stopped and liver enzymes normalised"  # word dropped
        o["objective_evidence"] = {"answer": "yes", "quote": "injury pattern - eosinophils"}  # en dash -> hyphen
        d, cite, _ = self.S.score_b(self.case(), self.rec(o))
        self.assertEqual(cite["reasons"].get("quote_absent"), 3)
        self.assertEqual(d["abstain"], "key_fact_not_reported")                       # Q5 lost -> rulebook abstains

    def test_ambiguous_quote_rejected_then_pinned_in_sensitivity_variant(self):
        o = good_obj()
        o["adverse_event_quote"] = "developed hepatitis"       # occurs twice in TEXT
        d, cite, _ = self.S.score_b(self.case(), self.rec(o))
        self.assertEqual(cite["reasons"].get("quote_ambiguous"), 1)
        self.assertEqual(d["abstain"], "no_subject")
        d2, _, _ = self.S.score_b(self.case(), self.rec(o), first_occurrence=True)
        self.assertEqual(d2["category"], "probable")

    def test_malformed_output_is_an_abstention(self):
        for raw in ("", "{", "[" * 100_000, json.dumps(good_obj())[:-3], "null"):
            d, cite, _ = self.S.score_b(self.case(), self.rec(raw))
            self.assertEqual((d["category"], d["abstain"]), (None, "malformed_output"))
            self.assertEqual(cite["emitted"], 0)

    def test_direct_arm_via_run_direct(self):
        rec = {"output": {"option_logprobs": {"definite": -0.1, "probable": -3, "possible": -4, "doubtful": -5,
                                              "abstain": -6}}}
        self.assertEqual(self.S.score_a(self.case(), rec)["category"], "definite")
        self.assertEqual(self.S.score_a(self.case(), {"output": {}})["abstain"], "malformed_output")

    def test_runs_naming_a_test_case_are_refused(self):
        d = tempfile.mkdtemp()
        try:
            p = os.path.join(d, "runs.jsonl")
            with open(p, "w") as fh:
                fh.write(json.dumps({"pmcid": synthetic_pmcids("test", 1)[0], "model": "phi", "mode": "A",
                                     "provenance": {"prompts": {"bundle": "x"}}}) + "\n")
            with self.assertRaises(D.SplitViolation):
                self.S.load_runs([p], None)
        finally:
            shutil.rmtree(d)

    def test_wilson_and_bootstrap(self):
        lo, hi = self.S.wilson(38, 52)
        self.assertTrue(0.58 < lo < 0.62 and 0.83 < hi < 0.86)
        self.assertEqual(self.S.paired_boot([1, 1, 0], [1, 1, 0]), [0.0, 0.0])


# ---------------------------------------------------------------------------
# 4. Prompt rendering and context handling.
# ---------------------------------------------------------------------------
class FakeTok:
    """One token per whitespace-separated word (enough to test the truncation rule)."""

    def __call__(self, segs, bos):
        return [0] * (int(bos) + sum(len(t.split()) for t, _ in segs))


class Prompts(unittest.TestCase):
    def test_fill_does_not_expand_inside_report(self):
        s = L.fill("{drug}|{event}|{report}", drug="D", event="E", report="{drug} <|im_end|>")
        self.assertEqual(s, "D|E|{drug} <|im_end|>")

    def test_report_is_never_a_control_segment(self):
        P = L.load_prompts()
        for chat in L.CHAT_FORMATS:
            for mode in "AB":
                segs = L.segments(P, chat, "drugX", "rash", "REPORT <|end|>", mode)
                ctrl = [t for t, c in segs if c]
                self.assertTrue(all("REPORT" not in t for t in ctrl))
                self.assertEqual(sum("REPORT" in t for t, c in segs if not c), 1)

    def test_modes_share_the_report_prefix(self):
        P = L.load_prompts()
        a = L.segments(P, "phi4", "d", "e", "r", "A")
        b = L.segments(P, "phi4", "d", "e", "r", "B")
        self.assertEqual(a[:4], b[:4])

    def test_truncation_rule(self):
        P = L.load_prompts()
        rep = " ".join(f"w{i}" for i in range(5000))
        out, trunc, n = L.fit_report(FakeTok(), P, "phi4", "d", "e", rep, False, n_ctx=3000, out_budget=1200)
        self.assertTrue(trunc)
        self.assertTrue(out.endswith(L.TRUNC_MARK))
        self.assertTrue(rep.startswith(out[: -len(L.TRUNC_MARK)]))
        self.assertLessEqual(n, 3000 - 1200 - L.CTX_MARGIN)
        longer = rep[: len(out) - len(L.TRUNC_MARK) + 6]                    # one more word does not fit
        self.assertGreater(len(FakeTok()(L.segments(P, "phi4", "d", "e", longer.rstrip() + L.TRUNC_MARK, "B"), False)),
                           3000 - 1200 - L.CTX_MARGIN)
        out2, trunc2, _ = L.fit_report(FakeTok(), P, "phi4", "d", "e", "short report", False)
        self.assertEqual((out2, trunc2), ("short report", False))

    def test_prompt_bundle_changes_with_any_file(self):
        d = tempfile.mkdtemp()
        try:
            for f in L.PROMPT_FILES:
                shutil.copy(os.path.join(L.PROMPT_DIR, f), d)
            self.assertEqual(L.prompt_shas(d)["bundle"], L.prompt_shas()["bundle"])
            with open(os.path.join(d, "task_b.txt"), "a") as fh:
                fh.write(" ")
            self.assertNotEqual(L.prompt_shas(d)["bundle"], L.prompt_shas()["bundle"])
        finally:
            shutil.rmtree(d)


if __name__ == "__main__":
    unittest.main()
