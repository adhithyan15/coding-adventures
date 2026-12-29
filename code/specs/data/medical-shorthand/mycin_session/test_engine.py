"""Injected execution controls and actual-asset structure, without model labels."""
import json
import tempfile
import unittest
from pathlib import Path

import core
from . import app, engine, knowledge
from .data import generate
from .test_domain import CATALOG, event


class MemoryStore:
    def __init__(self):
        self.objects = {}

    def put(self, raw):
        key = core.digest(raw)
        self.objects[key] = raw
        return key

    def get(self, key):
        return self.objects[key]


class EngineTests(unittest.TestCase):
    def test_meningitis_doses_and_unmapped_organisms(self):
        source = app.source_adapter(Path(__file__).parents[2] / "mycin-2026")
        store = MemoryStore()
        registry = knowledge.capture(source, store.put)
        draft = json.loads(source("treatment/antibiotics/formulary.json"))
        root = json.loads(source("treatment/antibiotics/cas/registry.json"))["root"]
        form = knowledge.prepare_formulary(draft, json.loads(source(f"treatment/antibiotics/cas/objects/{root}.json")))
        self.assertNotIn("s_pneumoniae_resistant", form["drugs"]["vancomycin"]["covers"])
        profile = {"age_band": "adult", "exclusions_complete": True, "exclusions": [], "risks_complete": True,
                   "risks": [], "resistance_complete": True, "resistance": []}
        observed = []
        def run(name, program, verified):
            observed.append(program)
            organism = "bacterial_meningitis" if "meningitis" in name else "s_pneumoniae"
            return {"ranked": [{"hypothesis": organism, "normalized_share": 1, "posterior": .9,
                                 "proof": [{"kind": "contribution"}]}], "program_sha256": core.digest(program),
                    "check": {"outcome": "unsat" if name == "dose_vancomycin" else "sat_real"},
                    "optimize": {"outcome": "infeasible", "assignments": []}}
        config = {"domain": "meningitis", "formulary": "f" * 64, "profile": "e" * 64}
        report = engine.consultation(config, [event("fever", "obs_fever_present")], registry, CATALOG, form, profile, run, store.put)
        self.assertEqual(report["therapy"]["status"], "infeasible")
        self.assertEqual(report["therapy"]["dose_feasibility"]["vancomycin"]["status"], "unsat")
        self.assertIn(b"constrain x_vancomycin <= 0", observed[-1])

    def test_bounded_assets_and_native_only_orchestration(self):
        source = app.source_adapter(Path(__file__).parents[2] / "mycin-2026")
        store = MemoryStore()
        registry = knowledge.capture(source, store.put)
        knowledge.validate_registry(registry)
        form = knowledge.prepare_formulary(json.loads(source("diagnosis/bacteremia/bsi-formulary.json")))
        profile = {"age_band": "adult", "exclusions_complete": True, "exclusions": [], "risks_complete": True,
                   "risks": [], "resistance_complete": True, "resistance": []}
        called = []
        def run(name, program, verified):
            called.append((name, verified))
            return {"ranked": [{"hypothesis": "enteric_gnb", "normalized_share": 1, "posterior": .7,
                                 "proof": [{"kind": "contribution"}]}], "program_sha256": core.digest(program),
                    "optimize": {"outcome": "optimal", "assignments": [{"name": "x_ceftriaxone", "value": 1}]}}
        events = [event("urinary source", "obs_infection_source_urinary")]
        config = {"domain": "bacteremia", "formulary": "f" * 64, "profile": "e" * 64}
        report = engine.consultation(config, events, registry, CATALOG, form, profile, run, store.put)
        self.assertEqual(report["therapy"]["selected"], ["ceftriaxone"])
        self.assertEqual(report["therapy"]["dose_feasibility"]["ceftriaxone"]["status"], "not modeled")
        self.assertTrue(any(name == "coverage" for name, _ in called))
        self.assertTrue(all("infection_source" not in name for name, _ in called))
        report = engine.consultation(config, events, registry, CATALOG, form, None, run, store.put)
        self.assertEqual(report["therapy"]["status"], "withheld")
        self.assertEqual(report["questions"][0]["field"], "age_band")
        bad = {**registry, "domains": {**registry["domains"], "bacteremia": {f"finding_{n}": ["present"] for n in range(33)}}}
        before = len(called)
        with self.assertRaises(core.Invalid):
            engine.consultation(config, events, bad, CATALOG, form, profile, run, store.put)
        self.assertEqual(len(called), before)

    def test_typed_frames_and_transition_proofs(self):
        store = MemoryStore()
        question = {"field": "fever", "allowed_values": ["present", "absent"], "id": "q"}
        for text, kind in ((b"present", "typed_answer"), (b"unknown", "typed_status"), (b"unavailable", "typed_status")):
            row = app.recorded_event(store, "r" * 64, CATALOG, text, question=question, replace=True)
            self.assertEqual(row["kind"], kind)
            self.assertEqual(row["model_calls"], 0)
            self.assertEqual(len(app.restore_events(store, [row], CATALOG)), 1)
        with self.assertRaises(core.Invalid):
            app.recorded_event(store, "r", CATALOG, b"present", replace=True)
        with self.assertRaises(core.Invalid):
            app.recorded_event(store, "r", CATALOG, b"x" * 129)
        base = {k: None for k in ("format", "domain", "code", "binaries", "catalog", "table", "mapping_source",
                                  "formulary", "formulary_sources", "profile", "reader", "registry")}
        parent = {**base, "depth": 0, "events": [], "new_model_calls": 1}
        parent["reader_mode"] = "single_pass"
        child = {**parent, "depth": 1, "events": [row], "new_model_calls": 0, "reader": row["reader"]}
        parent["reader"] = row["reader"]
        app.transition(child, parent, {"questions": [question]})
        app.transition({**child, "events": []}, parent, {"questions": []})
        for bad in ({**child, "domain": "changed"}, {**child, "events": [row, row]},
                    {**child, "new_model_calls": 1}, {**child, "registry": "changed"}):
            with self.assertRaises(core.Invalid):
                app.transition(bad, parent, {"questions": [question]})
        with self.assertRaises(core.Invalid):
            app.transition(child, parent, {"questions": []})
        for raw in (b'{"a":1,"a":2}', b'{"a":NaN}'):
            with self.assertRaises(core.Invalid):
                app.decode(raw)

    def test_pass_accounting_rejects_boolean_or_contextless_roots(self):
        class IdentityOnly:
            identity = {}
        base = {"format": "mycin_consultation_v1", "domain": "bacteremia", "code": app.check_code(),
                "binaries": {}, "depth": 0, "parent": None, "new_model_calls": 1,
                "events": [{"kind": "compact_prose_reader", "model_calls": 1, "question": None, "replace_fields": []}]}
        bad_event = {**base["events"][0], "model_calls": True}
        bad_kind = {**base["events"][0], "kind": "typed_answer"}
        for bad in ({**base, "new_model_calls": True}, {**base, "new_model_calls": 2},
                    {**base, "events": [bad_event]}, {**base, "events": [bad_kind]}):
            with self.assertRaises(core.Invalid):
                app.regenerate(bad, None, Path("unused"), IdentityOnly())

    def test_dataset_and_path_controls(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = generate(root / "data", count=128, eval_count=16)
            self.assertEqual(manifest["audit"]["records"], {"train": 128, "dev": 16, "test": 16})
            selected = app.source_adapter(root / "data")
            self.assertTrue(selected("catalog.json"))
            for path in ("../escape", "/escape", "bad\\path"):
                with self.assertRaises(core.Invalid):
                    selected(path)
            for setting in ({"count": 127}, {"eval_count": 15}, {"seed": -1}):
                with self.assertRaises(core.Invalid):
                    generate(root / "invalid", **setting)


if __name__ == "__main__":
    unittest.main()
