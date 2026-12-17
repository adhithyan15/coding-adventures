"""Tests for the ADJ106 extractor stack that need no trained weights.

    python -m unittest test_extractor        (from this directory, with the JAX venv)

A *fake* injected extractor stands in for the model, which is precisely the point of the
interface: the gate, the rulebook and the verifier are exercised against producers that lie.
"""

import copy
import json
import unittest

import adj106_core as C
import forge as F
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


THR = {"item": 0.0, "other": 0.0}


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
        self.assertEqual(y.shape, (C.NLAYER, C.W))
        yb = y[1]                                               # route lives in layer B
        self.assertTrue((yb[5:10] == -1).all() and (yb[10:] == -2).all() and (yb[:5] == 0).all())
        self.assertTrue((y[0, :10] == 0).all() and (y[0, 10:] == -2).all())   # layer A: all O, then padding
        y = C.label_window(kept, 0, 20)
        self.assertEqual(int(y[1, 5]), C.b_label(kept[0]["_class"]))
        self.assertTrue((y[1, 6:15] == C.i_label(kept[0]["_class"])).all())

    def test_nesting_across_layers_is_kept_within_a_layer_resolved(self):
        """v2: an item sentence holding a drug mention keeps both (different layers); two
        overlapping facts of the same layer still resolve by priority."""
        item = fact("dechallenge", "The rash resolved after the drug was stopped.", "positive")
        s, e = span("rash", 1)                                   # the "rash" inside the item sentence
        ae_inside = dict(predicate="ae_mention", polarity="present", value=None, quote="rash", byte_start=s, byte_end=e)
        other_item = dict(item, predicate="dechallenge", value="negative", byte_start=item["byte_start"] + 4)
        kept, dropped = C.resolve_facts([item, ae_inside, other_item])
        self.assertEqual(sorted((f["predicate"], f["value"]) for f in kept),
                         [("ae_mention", None), ("dechallenge", "positive")])
        self.assertEqual([f["value"] for f in dropped], ["negative"])
        y = C.label_window(kept, 0, len(TEXT.encode()))
        self.assertEqual(int(y[0, item["byte_start"]]), C.b_label(C.CLASS_ID[("dechallenge", "positive")]))
        self.assertEqual(int(y[1, s]), C.b_label(C.CLASS_ID[("ae_mention", "")]))
        self.assertTrue((y[0, s:e] == C.i_label(C.CLASS_ID[("dechallenge", "positive")])).all())

    def test_layers_partition_the_classes(self):
        self.assertEqual(C.LAYER_NLAB, (45, 31))
        for c in range(C.NC):
            L = C.layer_of(c)
            self.assertEqual(L == 0, C.CLASSES[c][0] in C.ITEM_PREDS)
            self.assertTrue(1 <= C.b_label(c) < C.LAYER_NLAB[L] and C.i_label(c) == C.b_label(c) + 1)

    def test_tier_annotation_masks(self):
        """A layer a tier does not annotate adds exactly zero loss: PHEE trains layer B only, real layer A only."""
        p = C.init(jax.random.PRNGKey(3))
        x = np.full((1, C.W), C.PAD, np.int32)
        x[0, :40] = np.frombuffer(TEXT.encode()[:40], np.uint8)
        y = np.full((1, C.NLAYER, C.W), -2, np.int32)
        y[0, :, :40] = 0

        def loss(tier, y):
            return float(C.loss_fn(p, dict(x=x, y=y, tier=np.array([C.TIER_ID[tier]], np.int32))))
        y_a = y.copy()
        y_a[0, 0, :40] = C.b_label(0)                          # change only the item-layer labels
        self.assertEqual(loss("phee", y), loss("phee", y_a))     # PHEE ignores layer A
        self.assertNotEqual(loss("template", y), loss("template", y_a))
        y_b = y.copy()
        y_b[0, 1, :40] = C.b_label(C.N_ITEM_CLASSES)
        self.assertEqual(loss("real_naranjo", y), loss("real_naranjo", y_b))   # real ignores layer B
        self.assertNotEqual(loss("phee", y), loss("phee", y_b))

    def test_class_roundtrip(self):
        for c in range(C.NC):
            self.assertEqual(C.class_of_fact(C.fact_from_class(c)), c)

    def test_viterbi_never_starts_inside_a_span(self):
        rng = np.random.default_rng(0)
        for _ in range(20):
            path = C.viterbi(np.log(rng.dirichlet(np.ones(C.LAYER_NLAB[_ % 2]), 40)))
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
        o = P.sign(P.DEMO_KEYS, dict(index=0, kind="fact_add", by="reviewer:alice", input_sha256=P.C.sha_bytes(TEXT.encode()),
                                     predicate="dechallenge", value="positive", byte_start=s, byte_end=e))
        r = P.run_case(Fake(facts), TEXT, overrides=[o], keys=P.DEMO_KEYS)
        self.assertEqual(r["rulebook"]["naranjo"]["answers"]["3"], "yes")
        forged = dict(o, value="negative")
        r2 = P.run_case(Fake(facts), TEXT, overrides=[forged], keys=P.DEMO_KEYS)
        self.assertEqual(r2["rulebook"]["naranjo"]["answers"]["3"], "not_reported")
        self.assertEqual(r2["overrides"]["ignored"][0]["reason"], "bad_signature")

    def test_override_cannot_smuggle_a_misquote(self):
        o = P.sign(P.DEMO_KEYS, dict(index=0, kind="fact_add", by="reviewer:bob", input_sha256=P.C.sha_bytes(TEXT.encode()),
                                     predicate="dechallenge", value="positive", byte_start=0, byte_end=500000))
        r = P.run_case(Fake(GOOD[:3]), TEXT, overrides=[o], keys=P.DEMO_KEYS)
        self.assertEqual(r["overrides"]["ignored"][0]["reason"], "malformed:ValueError")   # refused before the gate
        self.assertEqual(len(r["facts"]), 3)

    def test_phrase_rule_matches_by_bytes_only(self):
        o = P.sign(P.DEMO_KEYS, dict(index=0, kind="phrase_rule", by="reviewer:alice", pattern="No other cause was found.",
                                     predicate="alternative_causes", value="present"))
        sha = P.C.sha_bytes(TEXT.encode())
        self.assertTrue(P.override_matches(o, sha, TEXT.encode()))
        self.assertFalse(P.override_matches(o, sha, b"nothing relevant"))
        r = P.run_case(Fake(GOOD), TEXT, overrides=[o], keys=P.DEMO_KEYS)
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
        return V.verify(rec, raw or self.raw, self.p, self.wsha, {}, skip, thresholds=THR)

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
            self.assertTrue(V.verify(bad, self.raw, self.p, self.wsha, {}, True).failed)


    # ---- round-1 security review ------------------------------------------------------------
    def test_forged_unscored_candidate_is_caught_by_whole_record_replay(self):
        R = self.verify(F.forge_inject(self.rec, self.raw))
        self.assertTrue(any(r["check"] == "h.replay" for r in R.failed), R.rows)

    def test_relabelled_kind_cannot_drop_the_checks(self):
        forged = F.forge_kind(self.rec, self.raw)
        pins = dict(weights="0" * 64, code="0" * 64)
        R = V.verify(forged, self.raw, self.p, self.wsha, {}, False, pins, thresholds=THR)
        self.assertTrue(R.failed)                                    # pins + replay inputs given: FAIL
        R = V.verify(forged, self.raw, self.p, self.wsha, {}, False, thresholds=THR, expect_kind="pointer-tagger")
        self.assertTrue(R.failed)
        R = V.verify(forged, self.raw, None, None, {}, True)         # no pins at all: not replayable
        self.assertFalse(R.failed)
        self.assertTrue(R.unreplayed)
        self.assertEqual(R.verdict()[1], 2)                          # exits non-zero unless --allow-unreplayable
        self.assertEqual(R.verdict(allow_unreplayable=True)[1], 0)

    def test_thresholds_come_from_the_operator(self):
        r = copy.deepcopy(self.rec)
        r["model"]["extractor"]["thresholds"] = {"item": 0.0, "other": 0.0}
        self.assertEqual(V.verify(F.refresh(r), self.raw, self.p, self.wsha, {}, False, thresholds=THR).failed, [])
        self.assertTrue(V.verify(self.rec, self.raw, self.p, self.wsha, {}, False, thresholds={"item": 0.9, "other": 0.9}).failed)
        self.assertTrue(V.verify(self.rec, self.raw, self.p, self.wsha, {}, False).failed)     # none supplied

    def test_edits_to_withheld_and_item_states_and_mention_polarity(self):
        for mut in (lambda r: r["extraction"]["withheld"].append(dict(predicate="route", reason="below_threshold", score=0.1)),
                    lambda r: r["item_states"].update(dechallenge=dict(state="reported", facts=["e0"])),
                    lambda r: r["extraction"]["candidates"][0].update(
                        polarity="negated" if r["extraction"]["candidates"][0]["polarity"] == "present" else "present")):
            r = copy.deepcopy(self.rec)
            mut(r)
            self.assertTrue(self.verify(F.refresh(r)).failed)

    def test_evil_rulebook_is_never_executed(self):
        import os
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            marker = os.path.join(d, "ran")
            evil = os.path.join(d, "naranjo.py")
            with open(evil, "w") as fh:
                fh.write(f"open({marker!r}, 'w').write('x')\n")
            R = V.verify(self.rec, self.raw, self.p, self.wsha, {}, True, rulebook_path=evil)
            self.assertTrue(R.failed)
            self.assertFalse(os.path.exists(marker))
            pinned = V.verify(self.rec, self.raw, self.p, self.wsha, {}, True, dict(rulebook=P.rulebook_sha256()))
            self.assertEqual(pinned.failed, [])

    def test_override_set_is_authoritative_and_keys_are_explicit(self):
        sha = C.sha_bytes(self.raw)
        o = P.sign(P.DEMO_KEYS, dict(index=3, kind="fact_set", by="reviewer:alice", input_sha256=sha, predicate="route",
                                     value=None, byte_start=0, byte_end=6))
        rec = P.run_case(self.ex, TEXT, overrides=[o], keys=P.DEMO_KEYS)
        self.assertEqual(rec["overrides"]["applied"][0]["index"], 3)
        kw = dict(thresholds=THR)
        self.assertEqual(V.verify(rec, self.raw, self.p, self.wsha, P.DEMO_KEYS, False, overrides=[o], **kw).failed, [])
        # the override deleted from the record AND from the operator's file would verify, but the
        # operator's file is authoritative: deleting it from the record only is caught
        stripped = copy.deepcopy(self.rec)
        self.assertTrue(V.verify(stripped, self.raw, self.p, self.wsha, P.DEMO_KEYS, False, overrides=[o], **kw).failed)
        self.assertTrue(V.verify(rec, self.raw, self.p, self.wsha, P.DEMO_KEYS, False, overrides=[], **kw).failed)
        # no keys: any override-bearing record FAILs
        self.assertTrue(V.verify(rec, self.raw, self.p, self.wsha, {}, False, overrides=[o], **kw).failed)
        R = V.verify(rec, self.raw, self.p, self.wsha, {}, False, overrides=[o], allow_demo_keys=True, **kw)
        self.assertEqual(R.failed, [])
        self.assertEqual(R.verdict()[1], 3)                          # demo keys: never exit 0
        # an unsigned index is ignored, and the signed index is part of the signature
        bad = dict(o, index=4)
        self.assertEqual(P.apply_overrides(self.raw, sha, [], [bad], P.DEMO_KEYS)[2][0]["reason"], "bad_signature")

    def test_phrase_rule_is_linear_and_bounded(self):
        import time
        o = P.sign(P.DEMO_KEYS, dict(index=0, kind="phrase_rule", by="reviewer:alice", pattern="a", predicate="route", value=None))
        raw = b"a" * 200000
        t = time.time()
        _, applied, ignored = P.apply_overrides(raw, C.sha_bytes(raw), [], [o], P.DEMO_KEYS)
        self.assertLess(time.time() - t, 2.0)
        self.assertEqual((applied, ignored[0]["reason"]), ([], "rejected_by_limits_or_unknown_kind"))
        long = P.sign(P.DEMO_KEYS, dict(index=0, kind="phrase_rule", by="reviewer:alice", pattern="abcdefgh", predicate="route", value=None))
        raw = b"abcdefgh" * 5000
        _, applied, ignored = P.apply_overrides(raw, C.sha_bytes(raw), [], [long], P.DEMO_KEYS)
        self.assertEqual(applied, [])                                # more than MAX_OCCURRENCES

    def test_hostile_record_shapes_never_raise(self):
        def hostile(r):
            yield dict(r, facts=[{"predicate": ["x"], "polarity": {}, "value": [], "attrs": 5, "byte_start": "a"}])
            yield dict(r, decision=dict(r["decision"], min_conf="x", confidence=None))
            yield dict(r, gate=dict(r["gate"], admitted=5))
            yield dict(r, extraction=dict(r["extraction"], candidates=[1, 2]))
            yield dict(r, overrides=dict(applied=[{"override": 3}], ignored=[]))
            yield dict(r, input=dict(r["input"], length="9"))
            yield dict(r, rulebook=None)
        for bad in hostile(self.rec):
            R = V.verify(F.refresh(bad), self.raw, self.p, self.wsha, {}, True)
            self.assertTrue(R.failed)

    def test_min_conf_is_an_operator_anchor(self):
        def fresh(r):
            r["record_sha256"] = P.record_hash(r)
            return r
        up = copy.deepcopy(self.rec)
        up["decision"].update(min_conf=1.0, abstain="low_confidence", category=None)
        R = V.verify(fresh(up), self.raw, self.p, self.wsha, {}, True, thresholds=THR)
        self.assertIn("g.min_conf", {r["check"] for r in R.failed})
        inf = copy.deepcopy(self.rec)
        inf["decision"]["min_conf"] = float("inf")
        self.assertTrue(V.verify(fresh(inf), self.raw, self.p, self.wsha, {}, True, thresholds=THR).failed)
        R = V.verify(self.rec, self.raw, self.p, self.wsha, {}, True, thresholds=THR, min_conf=float("nan"))
        self.assertTrue(R.failed)
        hi = round(self.rec["decision"]["confidence"] + 0.01, 2)
        genuine = P.run_case(self.ex, TEXT, min_conf=hi)
        self.assertEqual(genuine["decision"]["min_conf"], hi)
        self.assertEqual(V.verify(genuine, self.raw, self.p, self.wsha, {}, False, thresholds=THR, min_conf=hi).failed, [])
        self.assertTrue(V.verify(genuine, self.raw, self.p, self.wsha, {}, False, thresholds=THR).failed)

    def test_closed_schema_and_unverified_fields(self):
        for path in (("model",), ("model", "extractor"), ("decision",), ("facts", 0)):
            r = copy.deepcopy(self.rec)
            node = r
            for k in path:
                node = node[k]
            node["surprise"] = 1
            r["record_sha256"] = P.record_hash(r)
            self.assertTrue(V.verify(r, self.raw, self.p, self.wsha, {}, True, thresholds=THR).failed, path)
        r = copy.deepcopy(self.rec)
        r["model"]["extractor"]["training"] = {"forged": True}
        r["record_sha256"] = P.record_hash(r)
        R = V.verify(r, self.raw, self.p, self.wsha, {}, False, thresholds=THR)
        self.assertEqual(R.failed, [])
        self.assertTrue(any("training" in u for u in R.unverified))
        R = V.verify(r, self.raw, self.p, self.wsha, {}, False, thresholds=THR, train_meta={})
        self.assertTrue(R.failed)

    def test_missing_train_meta_is_exit_4_unless_allowed(self):
        R = V.verify(self.rec, self.raw, self.p, self.wsha, {}, False, thresholds=THR)
        self.assertEqual((R.failed, R.training_unpinned), ([], True))
        self.assertEqual(R.verdict()[1], 4)
        msg, code = R.verdict(allow_unpinned_training=True)
        self.assertEqual(code, 0)
        self.assertIn("model.extractor.training", msg)              # the disclosure stays on the verdict line

    def test_full_anchors_give_a_plain_verified(self):
        meta = self.rec["model"]["extractor"]["training"]
        R = V.verify(self.rec, self.raw, self.p, self.wsha, {}, False, thresholds=THR, train_meta=meta)
        self.assertEqual(R.verdict(), ("VERIFIED", 0))               # numerics is known-excluded, not "unverified"
        self.assertTrue(any(r["check"] == "x.numerics" for r in R.rows))

    def test_numerics_values_are_short_printable_strings(self):
        self.assertIsNone(V.numerics_problem(C.numerics()))
        for bad in ({"jax": "x" * (V.NUMERICS_MAX_CHARS + 1)}, {"jax": "0.1\x1b[2J"}, {"jax": "\u00e9"}, {"jax": 1},
                    {"jax": None}, {"jax": ["a"]}, ["jax"]):
            self.assertIsNotNone(V.numerics_problem(bad), bad)
            r = copy.deepcopy(self.rec)
            r["numerics"] = bad if isinstance(bad, list) else dict(r["numerics"], **bad)
            r["record_sha256"] = P.record_hash(r)
            self.assertEqual([x["check"] for x in V.verify(r, self.raw, self.p, self.wsha, {}, True).failed], ["x.structure"], bad)

    def test_thresholds_refuse_bools_non_finite_and_extra_keys(self):
        self.assertIsNone(V.thresholds_problem({"item": 0.9, "other": 0}))
        for bad in ({"item": True, "other": 0.2}, {"item": 0.9, "other": False}, {"item": float("inf"), "other": 0.2},
                    {"item": float("nan"), "other": 0.2}, {"item": "0.9", "other": 0.2}, {"item": 0.9}, {"item": 0.9, "other": 0.2, "x": 1}, [0.9, 0.2]):
            self.assertIsNotNone(V.thresholds_problem(bad), bad)
            R = V.verify(self.rec, self.raw, self.p, self.wsha, {}, False, thresholds=bad)
            self.assertIn("h.thresholds", [x["check"] for x in R.failed], bad)

    def test_extractor_hashes_must_be_hex_and_report_is_escaped(self):
        # A record-supplied hash is printed in the report; a forged one carrying a newline and a
        # terminal escape must be rejected by the schema, and any detail text is escaped on print.
        for k in ("code_sha256", "weights_sha256"):
            r = copy.deepcopy(self.rec)
            r["model"]["extractor"][k] = "0" * 64 + "\nPASS forged\nVERIFIED\x1b[8m"
            r["record_sha256"] = P.record_hash(r)
            R = V.verify(r, self.raw, self.p, self.wsha, {}, True, thresholds=THR)
            self.assertTrue(R.failed, k)
            self.assertTrue(all(len(row["detail"]) < 400 for row in R.rows), k)
        self.assertEqual(V.printable("a\nb\x1b[8m"), "a\\nb\\x1b[8m")
        self.assertEqual(V.printable("plain 64 hex " + "a" * 64), "plain 64 hex " + "a" * 64)

    def test_numerics_must_have_the_producer_shape(self):
        self.assertIsNone(V.numerics_problem(self.rec["numerics"]))
        for k, v in (("devices", "independently audited, approved for clinical use"), ("backend", "gpu"),
                     ("jax", "0.12.1 (certified)"), ("xla_flags", "--ok=1 && rm -rf /"), ("dtype", "float64"),
                     ("jax", "0.CertifiedByFDA.ApprovedForClinicalUse.SeeAuditReport"),
                     ("xla_flags", "--approved_for_clinical_use=yes audited_by=FDA_2026 report=see.example.com")):
            num = dict(self.rec["numerics"], **{k: v})
            self.assertIsNotNone(V.numerics_problem(num), k)

    def test_numerics_flags_match_the_producer(self):
        src = open(C.__file__).read()
        self.assertIn(f'os.environ.setdefault("XLA_FLAGS", "{V.PRODUCER_XLA_FLAGS}")', src)
        self.assertIsNone(V.numerics_problem(dict(self.rec["numerics"], xla_flags="")))

    def test_gate_comparison_is_canonical_not_python_equality(self):
        # True == 1 in Python, but their canonical JSON differs, so a record whose fact score is `true` where
        # the gate computes `1` must fail e.gate even when replay is skipped (the replay is the only other check).
        real_gate = P.gate

        def gate_with_int_score(raw, cands):
            admitted, rejected = real_gate(raw, cands)
            admitted = copy.deepcopy(admitted)
            admitted[0]["score"] = 1
            return admitted, rejected

        r = copy.deepcopy(self.rec)
        r["facts"][0]["score"] = True
        r["record_sha256"] = P.record_hash(r)
        P.gate = gate_with_int_score
        try:
            R = V.verify(r, self.raw, self.p, self.wsha, {}, True, thresholds=THR)
        finally:
            P.gate = real_gate
        self.assertEqual([x["check"] for x in R.failed], ["e.gate"])

    def test_strict_json_and_depth(self):
        for bad in (b'{"a": 1, "a": 2}', b'{"a": NaN}', b'[Infinity]', b"[" * 100000, b'{"a": 1e400}', b'[-1E+999]',
                    b'{"t": {"item": 1e309}}'):
            with self.assertRaises((ValueError, RecursionError)):
                V.parse_json(bad)
        self.assertEqual(V.parse_json(b'{"a": [1, 2.5, 1e300]}'), {"a": [1, 2.5, 1e300]})

    def test_duplicate_override_index_is_ignored(self):
        raw = b"abcdefgh " * 4
        sha = C.sha_bytes(raw)
        a = P.sign(P.DEMO_KEYS, dict(index=3, kind="fact_drop", by="reviewer:alice", input_sha256=sha, predicate="route", byte_start=0, byte_end=3))
        b = P.sign(P.DEMO_KEYS, dict(index=3, kind="fact_drop", by="reviewer:alice", input_sha256=sha, predicate="route", byte_start=4, byte_end=7))
        _, applied, ignored = P.apply_overrides(raw, sha, [], [a, b], P.DEMO_KEYS)
        self.assertEqual(len(applied), 1)
        self.assertEqual(ignored[0]["reason"], "duplicate_index")

    def test_read_capped_refuses_endless_files(self):
        with self.assertRaises(ValueError):
            V.read_capped("/dev/zero", 1000)


class SilverTraining(unittest.TestCase):
    """README 12.8 / 12.9: the four-pool sampler and the silver gold, on hand-built records (no data files)."""

    def rec(self, pm, text, facts, tier="real_naranjo"):
        return dict(id=f"x-{pm}", tier=tier, split="train", text=text, facts=facts, provenance=dict(pmcid=pm),
                    meta=dict(item_answers={"2": dict(answer="yes", method="word"), "3": dict(answer=None, method="x"),
                                            "5": dict(answer="no", method="word")}, stated_total=4))

    def test_real_windows_of_a_silver_covered_document_keep_only_table_facts(self):
        import train_silver as TS

        long = ("The patient was well. " * 40 + "\n") * 3 + "Q2 | Yes | 2\n"
        row = long.rindex("Q2 | Yes | 2")
        f = dict(predicate="temporal_sequence", polarity="present", value="compatible", quote="Q2 | Yes | 2",
                 byte_start=len(long[:row].encode()), byte_end=len(long[:row].encode()) + 12)
        a, b = self.rec("PMC1", long, [f]), self.rec("PMC2", long, [dict(f)])
        n = len(C.windows(long.encode()))
        self.assertGreater(n, 2)
        w = TS.real_windows([a, b], {"PMC1"})
        self.assertEqual(len(w["x"]), n + 1)                 # PMC2 whole, PMC1 only its table-fact window
        self.assertEqual(w["narrative_windows_removed"], n - 1)
        self.assertTrue(w["has_fact"][0])
        self.assertEqual(TS.real_windows([a, b], set())["narrative_windows_removed"], 0)

    def test_sampler_mix_and_silver_shares_the_real_annotation(self):
        import train_silver as TS

        self.assertEqual(sum(TS.HP["mix"].values()), 32)
        self.assertEqual(TS.HP["mix"]["real_silver"], 6)
        self.assertEqual(int(round(6 * TS.HP["silver_pos_frac"])), 4)
        self.assertEqual(C.ANNOTATES["real_naranjo"], (True, False))

    def test_silver_gold_uses_the_table_answers_not_only_the_quoted_items(self):
        import evaluate_silver as ES

        text = "It began two days after the drug. Other causes were excluded."
        f = dict(id="f0", predicate="temporal_sequence", polarity="present", value="compatible",
                 quote="It began two days after the drug.", byte_start=0, byte_end=33)
        g = ES.silver_gold(self.rec("PMC1", text, [f], tier="real_silver"))
        self.assertEqual(len(g["kept"]), 1)
        self.assertEqual(g["answers"][2], "yes")
        self.assertEqual(g["answers"][5], "no")          # from the table, though no quote was accepted for it
        self.assertIsNone(g["answers"][3])               # ambiguous in the table: unknown, skipped
        self.assertEqual(g["score"], 4)
        self.assertEqual(g["stated_category"], "possible")


if __name__ == "__main__":
    unittest.main()
