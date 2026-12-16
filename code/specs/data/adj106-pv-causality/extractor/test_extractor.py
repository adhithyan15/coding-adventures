"""Tests for the ADJ106 extractor stack that need no trained weights.

    python -m unittest test_extractor        (from this directory, with the JAX venv)

A *fake* injected extractor stands in for the model, which is precisely the point of the
interface: the gate, the rulebook and the verifier are exercised against producers that lie.
"""

import copy
import json
import unittest

import adj106_core as C
import jax
import numpy as np
import pipeline as P
import verify_record as V

TEXT = ("A 68-year-old woman received amoxicillin. After 2 days she developed a rash. "
        "The rash resolved after the drug was stopped. No other cause was found. "
        "The timing was compatible.\n")


def span(quote, occurrence=0, text=TEXT):
    raw = text.encode()
    at = -1
    for _ in range(occurrence + 1):
        at = raw.find(quote.encode(), at + 1)
    return at, at + len(quote.encode())


def fact(pred, quote, value=None, polarity="present", **kw):
    s, e = span(quote)
    return dict(predicate=pred, polarity=polarity, value=value, quote=quote, byte_start=s, byte_end=e, **kw)


GOOD = [fact("drug_mention", "amoxicillin", "suspect"), fact("ae_mention", "a rash"),
        fact("drug_ae_link", "developed"),
        fact("temporal_sequence", "The timing was compatible.", "compatible"),
        fact("alternative_causes", "No other cause was found.", "absent"),
        fact("dechallenge", "The rash resolved after the drug was stopped.", "positive")]


class Fake:
    """An extractor that returns canned candidates (an LLM arm, a buggy model, an attacker)."""

    kind = "fake"

    def __init__(self, facts):
        self.facts = facts

    def extract(self, text):
        out = [dict(f, id=f"x{i}") for i, f in enumerate(self.facts)]
        return P.ExtractionResult(out, {})

    def model_block(self):
        return dict(kind=self.kind)


class WindowTests(unittest.TestCase):
    def test_windows_are_disjoint_ordered_and_bounded(self):
        for text in (TEXT, "x" * 1000, "a. B. " * 200, "1. Did it?\n2. Did it?\n" * 30, "é" * 400):
            raw = text.encode()
            ws = C.windows(raw)
            self.assertTrue(all(e - s <= C.W for s, e in ws), text[:10])
            self.assertTrue(all(a[1] <= b[0] for a, b in zip(ws, ws[1:])))
            self.assertEqual(ws[0][0], 0)
            self.assertEqual(ws[-1][1], len(raw))
            self.assertEqual(b"".join(raw[s:e] for s, e in ws), raw)
            for s, _ in ws:                                      # never cut inside a UTF-8 character
                self.assertFalse(s < len(raw) and 0x80 <= raw[s] < 0xC0)

    def test_list_numbers_do_not_split_rows(self):
        raw = b"intro.\n3. Did the event improve? | +1\n4. Did it reappear? | +2\n"
        starts = [s for s, _ in C.segments(raw)]
        self.assertNotIn(raw.index(b"Did the event"), starts)

    def test_resolve_overlap_priority(self):
        a = dict(predicate="drug_mention", polarity="present", value="concomitant", byte_start=0, byte_end=5)
        b = dict(a, value="suspect")
        c = dict(predicate="ae_mention", polarity="present", value=None, byte_start=10, byte_end=12)
        kept, dropped = C.resolve_facts([a, b, c])
        self.assertEqual([f["value"] for f in kept], ["suspect", None])
        self.assertEqual(len(dropped), 1)

    def test_label_window_marks_straddlers_ignored(self):
        f = dict(predicate="route", polarity="present", value=None, byte_start=5, byte_end=15)
        kept, _ = C.resolve_facts([f])
        y = C.label_window(kept, 0, 10)
        self.assertTrue((y[5:10] == -1).all() and (y[10:] == -2).all() and (y[:5] == 0).all())
        y = C.label_window(kept, 0, 20)
        self.assertEqual(int(y[5]), C.b_label(kept[0]["_class"]))
        self.assertTrue((y[6:15] == C.i_label(kept[0]["_class"])).all())

    def test_class_roundtrip(self):
        for c in range(C.NC):
            self.assertEqual(C.class_of_fact(C.fact_from_class(c)), c)

    def test_viterbi_never_starts_inside_a_span(self):
        rng = np.random.default_rng(0)
        for _ in range(20):
            path = C.viterbi(np.log(rng.dirichlet(np.ones(C.NLAB), 40)))
            for t, lab in enumerate(path.tolist()):
                if lab and lab % 2 == 0:                         # I-c needs B-c / I-c of the same class before
                    self.assertTrue(t > 0 and path[t - 1] in (lab - 1, lab))

    def test_weights_hash_changes_with_weights(self):
        p = C.init(jax.random.PRNGKey(0))
        q = C.init(jax.random.PRNGKey(1))
        self.assertNotEqual(C.weights_sha256(p), C.weights_sha256(q))
        self.assertEqual(C.weights_sha256(p), C.weights_sha256(C.init(jax.random.PRNGKey(0))))


class GateTests(unittest.TestCase):
    def run_one(self, facts, **kw):
        return P.run_case(Fake(facts), TEXT, **kw)

    def test_good_case_gets_a_category(self):
        r = self.run_one(GOOD)
        self.assertEqual(r["gate"]["rejected"], [])
        self.assertEqual(r["rulebook"]["naranjo"]["score"], 2 + 1 + 2)      # Q2 +2, Q3 +1, Q5 +2
        self.assertEqual(r["decision"]["category"], "probable")
        self.assertIsNone(r["decision"]["abstain"])

    def test_misquote_is_dropped_never_repaired(self):
        bad = [dict(f) for f in GOOD]
        bad[3] = dict(bad[3], byte_start=bad[3]["byte_start"] + 1, byte_end=bad[3]["byte_end"] + 1)
        r = self.run_one(bad)
        self.assertEqual(r["gate"]["rejected"][0]["reason"], "span_not_input_bytes")
        self.assertEqual(r["decision"]["abstain"], "key_fact_not_reported")      # temporal_sequence is gone

    def test_vocabulary_violations(self):
        for mutate, why in [
            (lambda f: f.update(predicate="liver_failure"), "predicate_outside_vocabulary"),
            (lambda f: f.update(value="maybe"), "value_outside_vocabulary"),
            (lambda f: f.update(polarity="negated"), "item_polarity_must_be_present"),
            (lambda f: f.update(polarity="not_reported"), "polarity_outside_vocabulary"),
            (lambda f: f.update(attrs={"role": "x"}), "attrs_outside_vocabulary"),
        ]:
            f = dict(GOOD[3])
            mutate(f)
            r = self.run_one([f])
            self.assertEqual([x["reason"] for x in r["gate"]["rejected"]], [why])

    def test_strict_span_rejects_negative_reversed_bool_and_overlong(self):
        for s, e in ((-5, 10), (10, 5), (True, 8), (0, 10**6), (3.0, 9)):
            f = dict(GOOD[0], byte_start=s, byte_end=e)
            self.assertEqual(self.run_one([f])["gate"]["admitted"], [], (s, e))

    def test_contradiction_abstains(self):
        f2 = fact("alternative_causes", "No other cause was found.", "present")
        r = self.run_one(GOOD + [f2])
        self.assertEqual(r["decision"]["abstain"], "contradiction")
        self.assertIsNone(r["decision"]["category"])

    def test_no_subject_and_key_fact_missing(self):
        self.assertEqual(self.run_one([])["decision"]["abstain"], "no_subject")
        r = self.run_one([f for f in GOOD if f["predicate"] != "alternative_causes"])
        self.assertEqual(r["decision"]["abstain"], "key_fact_not_reported")
        self.assertEqual(r["item_states"]["alternative_causes"]["state"], "not_reported")

    def test_low_confidence_abstention(self):
        scored = [dict(f, score=0.4) if f["predicate"] == "dechallenge" else dict(f, score=0.99) for f in GOOD]
        self.assertEqual(self.run_one(scored)["decision"]["category"], "probable")
        r = self.run_one(scored, min_conf=0.5)
        self.assertEqual(r["decision"]["abstain"], "low_confidence")
        self.assertEqual(r["decision"]["category_if_forced"], "probable")

    def test_record_hash_covers_everything(self):
        r = self.run_one(GOOD)
        r2 = copy.deepcopy(r)
        r2["decision"]["category"] = "definite"
        self.assertNotEqual(P.record_hash(r2), r["record_sha256"])


class QuoteJsonTests(unittest.TestCase):
    def test_quote_only_llm_output_is_located_or_rejected(self):
        ans = json.dumps({"facts": [
            {"predicate": "drug_mention", "value": "suspect", "quote": "amoxicillin"},
            {"predicate": "ae_mention", "quote": "a haemorrhage"},            # not in the text
            {"predicate": "route", "quote": "e"},                             # ambiguous
            {"predicate": "temporal_sequence", "value": "compatible", "quote": "The timing was compatible."},
        ]})
        ex = P.QuoteJsonExtractor(lambda text: ans, "stub-llm")
        res = ex.extract(TEXT)
        self.assertEqual([r["reason"] for r in res.rejected], ["quote_absent", "quote_ambiguous"])
        r = P.run_case(ex, TEXT)
        self.assertEqual(len(r["facts"]), 2)
        self.assertEqual(r["model"]["extractor"]["model_id"], "stub-llm")

    def test_garbage_completion_is_empty_not_an_exception(self):
        for ans in ("not json", '{"facts": 3}', "[]", ""):
            res = P.QuoteJsonExtractor(lambda t, a=ans: a).extract(TEXT)
            self.assertEqual(res.facts, [])

    def test_direct_answer_arm(self):
        class Direct:
            kind = "direct"

            def __init__(self, cat):
                self.cat = cat

            def answer(self, text):
                return {"category": self.cat}

        self.assertEqual(P.run_direct(Direct("probable"), TEXT), {"category": "probable", "abstain": None})
        self.assertEqual(P.run_direct(Direct("maybe"), TEXT)["abstain"], "invalid_category")
        self.assertEqual(P.run_direct(Direct(None), TEXT)["category"], None)
        self.assertEqual(P.score_arm_case("probable", "possible"), "wrong")


class OverrideTests(unittest.TestCase):
    def test_signed_fact_add_and_bad_signature(self):
        facts = [f for f in GOOD if f["predicate"] != "dechallenge"]
        s, e = span("The rash resolved after the drug was stopped.")
        o = P.sign(P.DEMO_KEYS, dict(kind="fact_add", by="reviewer:alice", input_sha256=P.C.sha_bytes(TEXT.encode()),
                                     predicate="dechallenge", value="positive", byte_start=s, byte_end=e))
        r = P.run_case(Fake(facts), TEXT, overrides=[o])
        self.assertEqual(r["rulebook"]["naranjo"]["answers"]["3"], "yes")
        forged = dict(o, value="negative")
        r2 = P.run_case(Fake(facts), TEXT, overrides=[forged])
        self.assertEqual(r2["rulebook"]["naranjo"]["answers"]["3"], "not_reported")
        self.assertEqual(r2["overrides"]["ignored"][0]["reason"], "bad_signature")

    def test_override_cannot_smuggle_a_misquote(self):
        o = P.sign(P.DEMO_KEYS, dict(kind="fact_add", by="reviewer:bob", input_sha256=P.C.sha_bytes(TEXT.encode()),
                                     predicate="dechallenge", value="positive", byte_start=0, byte_end=500000))
        self.assertTrue(P.run_case(Fake(GOOD[:3]), TEXT, overrides=[o])["gate"]["rejected"])

    def test_phrase_rule_matches_by_bytes_only(self):
        o = P.sign(P.DEMO_KEYS, dict(kind="phrase_rule", by="reviewer:alice", pattern="No other cause was found.",
                                     predicate="alternative_causes", value="present"))
        sha = P.C.sha_bytes(TEXT.encode())
        self.assertTrue(P.override_matches(o, sha, TEXT.encode()))
        self.assertFalse(P.override_matches(o, sha, b"nothing relevant"))
        r = P.run_case(Fake(GOOD), TEXT, overrides=[o])
        self.assertEqual(r["rulebook"]["naranjo"]["answers"]["5"], "yes")


class VerifierTests(unittest.TestCase):
    """verify_record against a record made by an untrained model (no weights file needed:
    the parameters are passed in memory)."""

    @classmethod
    def setUpClass(cls):
        cls.p = C.init(jax.random.PRNGKey(7))
        cls.wsha = C.weights_sha256(cls.p)
        cls.ex = P.PointerExtractor(cls.p, cls.wsha, {"item": 0.0, "other": 0.0}, {})
        cls.rec = P.run_case(cls.ex, TEXT)
        cls.raw = TEXT.encode()

    def verify(self, rec, raw=None, skip=False):
        return V.verify(rec, raw or self.raw, self.p, self.wsha, P.DEMO_KEYS, skip)

    def test_untampered_record_verifies_including_replay_and_locality(self):
        R = self.verify(self.rec)
        self.assertEqual(R.failed, [], R.rows)
        names = {r["check"] for r in R.rows}
        self.assertTrue({"h.replay", "g.decision", "d.facts", "e.gate"} <= names)

    def test_tampered_records_are_rejected(self):
        def refresh(r):
            r["record_sha256"] = P.record_hash(r)
            return r
        r = copy.deepcopy(self.rec)
        r["decision"]["category"] = "definite"
        self.assertTrue(self.verify(refresh(r)).failed)
        r = copy.deepcopy(self.rec)
        r["input"]["sha256"] = "0" * 64
        self.assertTrue(self.verify(refresh(r)).failed)
        r = copy.deepcopy(self.rec)
        r["facts"].append(dict(id="z", predicate="route", polarity="present", value=None, byte_start=0, byte_end=3, quote="XYZ"))
        self.assertTrue(self.verify(refresh(r)).failed)
        self.assertTrue(self.verify(self.rec, raw=self.raw + b" ").failed)

    def test_malformed_record_is_rejected_not_a_traceback(self):
        for bad in ({}, {"schema": P.SCHEMA}, [], None):
            self.assertTrue(V.verify(bad, self.raw, self.p, self.wsha, P.DEMO_KEYS, True).failed)


if __name__ == "__main__":
    unittest.main()
