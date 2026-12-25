"""Structural controls, not clinical accuracy labels or reader supervision."""
import copy
import json
import unittest
from pathlib import Path

import core
from . import app, domain, knowledge, therapy
from .build_catalog import build

CATALOG = json.loads(Path(__file__).with_name("catalog.json").read_bytes())


def event(text, key, *, kind="fact", polarity="affirmed", certainty="certain", time="current", subject="patient", name="event"):
    raw = {"items": [{"kind": kind, "subject": subject, "predicate": "mycin_observation", "value": key,
                      "polarity": polarity, "certainty": certainty, "time": time, "quote": text, "occurrence": 0}], "discards": []}
    return {"id": name, "interpretation": core.validate(text.encode(), raw)}


class ProjectionTests(unittest.TestCase):
    def test_catalog_and_binding_validation(self):
        base = json.loads((Path(__file__).parent.parent / "synthetic_reader/catalog.json").read_bytes())
        self.assertEqual(build(base), CATALOG)
        domain.validate_catalog_bindings(CATALOG)
        for change in ({"field": "bad)"}, {"mode": "guess"}, {"negative_value": "negative"}, {"extra": 1}):
            bad = copy.deepcopy(CATALOG)
            bad["mycin_bindings"][next(iter(bad["mycin_bindings"]))].update(change)
            with self.assertRaises(core.Invalid):
                domain.validate_catalog_bindings(bad)
        bad = copy.deepcopy(CATALOG)
        bad["mycin_bindings"].pop(next(iter(bad["mycin_bindings"])))
        with self.assertRaises(core.Invalid):
            domain.validate_catalog_bindings(bad)

    def test_negative_result_is_not_denied_positive(self):
        neg = event("CSF GS neg", "obs_csf_gram_stain_negative")
        denied = event("not CSF GS pos", "obs_csf_gram_stain_positive", polarity="denied")
        p = domain.project([neg, denied], CATALOG)
        self.assertEqual(p["accepted"]["csf_gram_stain"]["value"], "negative")
        self.assertIn("opposite not established", p["withheld"][0]["reason"])
        absence = event("no fever", "obs_fever_present", polarity="denied")
        self.assertEqual(domain.project([absence], CATALOG)["accepted"]["fever"]["value"], "absent")

    def test_scope_unknown_requests_and_unavailable(self):
        rows = [event("mum fever", "obs_fever_present", subject="mother"),
                event("prior fever", "obs_fever_present", time="historical"),
                event("?fever", "obs_fever_present", kind="query", polarity="unknown", certainty="unknown", time="unspecified"),
                event("maybe fever", "obs_fever_present", kind="uncertainty", certainty="possible"),
                event("CSF cx pending", "obs_csf_culture_unavailable"),
                event("CSF GS", "obs_csf_gram_stain_requested"), event("unmodeled", "outside_vocabulary")]
        p = domain.project(rows, CATALOG)
        self.assertFalse(p["accepted"])
        self.assertEqual(p["statuses"], {"csf_culture": "unavailable"})
        self.assertEqual(len(p["withheld"]), 7)

    def test_conflict_and_validated_correction(self):
        a = event("CSF GS pos", "obs_csf_gram_stain_positive")
        b = event("CSF GS neg", "obs_csf_gram_stain_negative", name="new")
        self.assertIn("csf_gram_stain", domain.project([a, b], CATALOG)["conflicts"])
        fixed = {**b, "replace_fields": ["csf_gram_stain"]}
        self.assertEqual(domain.project([a, fixed], CATALOG)["accepted"]["csf_gram_stain"]["value"], "negative")
        for bad in (event("mum fever", "obs_fever_present", subject="mother"),
                    event("maybe fever", "obs_fever_present", kind="uncertainty", certainty="possible"),
                    event("fever", "obs_fever_present")):
            with self.assertRaises(core.Invalid):
                domain.project([a, {**bad, "replace_fields": ["csf_gram_stain"]}], CATALOG)
        status = {"id": "status", "field": "csf_glucose", "status": "unknown", "interpretation": {"items": []}}
        self.assertEqual(domain.project([a, status], CATALOG)["statuses"], {"csf_glucose": "unknown"})

    def test_contextual_answers_and_byte_provenance(self):
        source = b"  absent\n"
        raw = domain.typed_completion(source, "fever", "absent", CATALOG)
        interpreted = core.validate(source, raw)
        self.assertEqual(interpreted["items"][0]["span"]["start"], 2)
        self.assertEqual(domain.project([{"id": "x", "interpretation": interpreted}], CATALOG)["accepted"]["fever"]["value"], "absent")
        for source, field, value in ((b"different", "age_band", "adult"), (b"negative", "fever", "negative")):
            with self.assertRaises(core.Invalid):
                domain.typed_completion(source, field, value, CATALOG)
        self.assertEqual(core.anchor("π; CSF GS neg".encode(), "CSF GS neg", 0)["start"], 4)

    def test_grouped_questions(self):
        p = {"accepted": {"fever": {"value": "absent"}}, "statuses": {"csf_culture": "unavailable"},
             "conflicts": {"csf_gram_stain": {}}, "withheld": []}
        base = {"ranked": [{"hypothesis": "a", "posterior": .5, "proof": []}]}
        trials = {("csf_gram_stain", v): {**base, "program_sha256": "a" * 64} for v in ("positive", "negative")}
        qs = domain.questions(p, {"fever": ["present", "absent"], "csf_culture": ["positive", "negative"],
                                  "csf_gram_stain": ["positive", "negative"]}, base, trials, {})
        self.assertEqual(len(qs), 1)
        self.assertEqual(len(qs[0]["outcomes"]), 2)
        self.assertEqual(qs[0]["reason"], "contradictory source values")
        self.assertEqual(domain.effect({})["evidence"], 0)


class MemoryStore:
    """Injected content-addressed store; no filesystem."""
    def __init__(self):
        self.objects = {}

    def put(self, raw):
        key = core.digest(raw)
        self.objects[key] = raw
        return key

    def get(self, key):
        return self.objects[key]


class TypedReplyTests(unittest.TestCase):
    def reply(self, text, field, allowed):
        store = MemoryStore()
        question = {"id": "q", "field": field, "allowed_values": allowed}
        meta = app.recorded_event(store, "0" * 64, CATALOG, text, question=question)
        return meta, domain.project(app.restore_events(store, [meta], CATALOG), CATALOG)

    def test_declared_value_named_unknown_is_an_answer(self):
        meta, p = self.reply(b"unknown", "infection_source", ["urinary", "unknown"])
        self.assertEqual((meta["kind"], meta["status"]), ("typed_answer", None))
        self.assertEqual(p["accepted"]["infection_source"]["value"], "unknown")

    def test_unknown_outside_the_domain_stays_a_status(self):
        meta, p = self.reply(b"unknown", "neutropenia", ["present", "absent"])
        self.assertEqual((meta["kind"], meta["status"]), ("typed_status", "unknown"))
        self.assertEqual(p["statuses"], {"neutropenia": "unknown"})
        self.assertNotIn("neutropenia", p["accepted"])


class KnowledgeTests(unittest.TestCase):
    def test_capture_and_import_containment(self):
        source = {"lib/meningitis.adj": b'import "vocab.adj"\n? disease\n',
                  "lib/vocab.adj": b'vocabulary {\n define fever : finding values [present, absent]\n}\n',
                  "diagnosis/organisms/organism-id.adj": b'likelihood {\n prior 0.5 for disease\n source "old" trust empirical\n contributes 2 from fever(present) to disease\n}\n? disease\n',
                  "diagnosis/bacteremia/source-id.adj": b'? disease\n',
                  "proofs/cost_to_correct.py": b'INTERACTS_FIX = """\ninteracts 0.5 when a(high) and b(low)\n for disease\n"""'}
        objects = {}
        def put(raw):
            key = core.digest(raw)
            objects[key] = raw
            return key
        reg = knowledge.capture(source.__getitem__, put, corrected=False)
        self.assertEqual(reg["domains"]["meningitis"]["fever"], ["present", "absent"])
        compiled = objects[reg["roots"]["organisms"]]
        self.assertIn(b"trust inferred", compiled)
        self.assertNotIn(b'"old"', compiled)
        p = domain.project([event("fever", "obs_fever_present")], CATALOG)
        self.assertIn(b"observe fever(present)", knowledge.clinical_program(reg, "meningitis", p))
        with self.assertRaises(core.Invalid):
            knowledge.clinical_program(reg, "outside", p)
        span = core.anchor(b"branch", "branch", 0)
        with self.assertRaises(core.Invalid):
            knowledge.clinical_program(reg, "meningitis", p, hypothetical=("fever", "absent", span))
        for bad in ("/escape", "../../escape", "x\\y"):
            with self.assertRaises(core.Invalid):
                knowledge.normalize_path("lib/a.adj", bad)
        self.assertEqual(knowledge.normalize_path("lib/a.adj", "../other.adj"), "other.adj")
        self.assertEqual(knowledge.captured_imports(b'% import "x"\nsource "import x"\n'), [])
        for raw in (b'observe fever(present) import "vocab.adj"', b'import "vocab.adj" % extra',
                    b'prior 0.5 for x\nimport\n"vocab.adj"'):
            with self.assertRaises(core.Invalid):
                knowledge.captured_imports(raw)
        with self.assertRaises(core.Invalid):
            knowledge.domains(b"define fever : finding values [bad), absent]")
        with self.assertRaises(core.Invalid):
            knowledge.capture({**source, "lib/vocab.adj": b'import "meningitis.adj"\n'}.__getitem__, put, corrected=False)


class TherapyTests(unittest.TestCase):
    def setUp(self):
        self.form = {"drugs": {"a": {"covers": ["x"], "contraindications": ["allergy"], "tier": 1,
                                     "dose": {"floor_mg_per_kg": 15, "ceiling_base_mg_per_kg": 20,
                                              "ceiling_penalty_mg_per_kg": {"renal": 6}}},
                               "b": {"covers": [], "contraindications": [], "tier": 2}},
                     "combinations": [{"drugs": ["a", "b"], "covers": "y"}]}
        self.profile = {"age_band": "adult", "exclusions_complete": True, "exclusions": [], "risks_complete": True,
                        "risks": [], "resistance_complete": True, "resistance": []}

    def test_constraints_and_feasibility(self):
        therapy.validate_formulary(self.form)
        therapy.profile_check(self.profile, self.form)
        program, ledger = therapy.cover_program(self.form, ["y", "uncoverable"],
                                               {**self.profile, "exclusions": ["allergy"]}, ["b"])
        for text in (b"constrain x_a <= 0", b"constrain x_b <= 0", b"y_combo_0 - (x_a + x_b) >= -1", b"constrain 0 >= 1"):
            self.assertIn(text, program)
        self.assertEqual(ledger["coverage"], ["y", "uncoverable"])
        defeated, _ = therapy.cover_program(self.form, ["y"], {**self.profile, "resistance": [["a", "y"]]}, [])
        self.assertNotIn(b"symbol y_combo", defeated)
        self.assertIn(b"ceiling(14)", therapy.dose_program(self.form["drugs"]["a"], ["renal"]))
        self.assertIsNone(therapy.dose_program(self.form["drugs"]["b"], []))

    def test_null_dose_is_no_dose_model(self):
        form = copy.deepcopy(self.form)
        form["drugs"]["b"]["dose"] = None
        therapy.validate_formulary(form)
        therapy.profile_check(self.profile, form)

    def test_invalid_context_and_blockers(self):
        for change in ({"risks": ["unmodeled"]}, {"exclusions": ["unmodeled"]}, {"age_band": "unknown"},
                       {"risks_complete": 1}, {"resistance": [["a", "z"]]}, {"resistance": [["no", "x"]]},
                       {"resistance": ["a"]}, {"resistance": [["a", "x"], ["a", "x"]]}):
            with self.assertRaises(core.Invalid):
                therapy.profile_check({**self.profile, **change}, self.form)
        with self.assertRaises(core.Invalid):
            therapy.profile_check({}, self.form)
        for values in (["x", "x"], ["bad)"], "x"):
            with self.assertRaises(core.Invalid):
                therapy.tokens(values)
        p = {"accepted": {}, "conflicts": {}, "withheld": []}
        self.assertIn("explicit complete therapy context missing", therapy.blockers(None, p, [], self.form, {}))
        bad = {"accepted": {"age_band": {"value": "adult"}}, "conflicts": {"a": {}},
               "withheld": [{"reason": "uncertain interpretation"}]}
        reasons = therapy.blockers({**self.profile, "age_band": "neonate", "risks_complete": False}, bad,
                                  [{"interpretation": {"uninterpreted": [1]}}], self.form, {}, bacterial_supported=False)
        self.assertEqual(len(reasons), 8)
        targets, missing, _ = therapy.targets({"ranked": [{"hypothesis": "group_b_strep", "normalized_share": 1}]}, meningitis=True)
        self.assertEqual((targets, missing), ([], ["group_b_strep"]))


if __name__ == "__main__":
    unittest.main()
