"""Source/split/byte/scale controls, with no fabricated clinical gold claim."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import core
from . import app, render


class SourceTests(unittest.TestCase):
    def test_basis_license_authority_and_quotes(self):
        selected = app.source_reader(app.HERE / "basis")
        cues = render.profile(selected)
        registry = json.loads(selected("registry.json"))
        self.assertEqual(len(registry["sources"]), 14)
        self.assertEqual(len(registry["observed_style_anchors"]), 35)
        self.assertEqual(len(cues["basis_sha256"]), 64)
        for patch in ("split", "license", "quote", "hash", "duplicate"):
            changed = copy.deepcopy(registry)
            pm = next(s for s in changed["sources"] if s["id"].startswith("PMC"))
            if patch == "split":
                pm["original_split"] = "test"
            elif patch == "license":
                pm["license_url"] = "https://creativecommons.org/licenses/by-nc/4.0/"
            elif patch == "quote":
                changed["observed_style_anchors"][0]["quote"] = "invented"
            elif patch == "hash":
                pm["snapshot"]["sha256"] = "0" * 64
            else:
                changed["sources"][1] = changed["sources"][0]
            def supplied(name):
                return core.canonical(changed) if name == "registry.json" else selected(name)
            with self.assertRaises(core.Invalid):
                render.profile(supplied)
        for name in ("../escape", "/etc/passwd", "registry.json/else"):
            with self.assertRaises(core.Invalid):
                selected(name)

    def test_meaning_splits_and_deterministic_utf8_spans(self):
        catalog = json.loads((app.HERE / "catalog.json").read_bytes())
        cues = render.profile(app.source_reader(app.HERE / "basis"))
        render.validate_inputs(catalog, cues)
        for split in render.FAMILIES:
            for index in range(60):
                row = render.record(catalog, cues, split, index, 41)
                self.assertEqual(row, render.record(catalog, cues, split, index, 41))
                self.assertEqual(render.semantic_split(row["items"]), render.semantic_split(list(reversed(row["items"]))))
                for item in row["items"]:
                    self.assertTrue(row["text"].encode()[item["start"]:item["end"]].decode())
        for args in (("bad", 0, 1), ("train", -1, 1)):
            with self.assertRaises(core.Invalid):
                render.record(catalog, cues, *args)
        with self.assertRaises(core.Invalid):
            render.validate_inputs(catalog, {})

    def test_shards_exact_regeneration_and_fail_closed_drift(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            corpus = root / "corpus"
            manifest = app.generate(corpus, count=512, eval_count=16, shard_size=128, seed=81)
            m, catalog, cues = app.load(corpus)
            self.assertEqual(m, manifest)
            for patch in ({"seed": "huge"}, {"seed": True}, {"context": 256},
                          {"tier": "reviewed"}, {"clinical_validation": True}):
                with self.assertRaises(core.Invalid):
                    app.load(corpus, manifest_raw=core.canonical({**m, **patch}))
            self.assertEqual(app.load(corpus, manifest_raw=(corpus / "manifest.json").read_bytes())[0], m)
            accepted = [r for split in render.FAMILIES for r in app.rows(corpus, m, catalog, cues, split)]
            self.assertEqual(len(accepted), 544)
            self.assertEqual(manifest["uniqueness"]["distinct_notes"], 544)
            for row in accepted:
                self.assertEqual(render.semantic_split(row["items"]), row["split"])
            with self.assertRaises(FileExistsError):
                app.generate(corpus, count=128, eval_count=16)
            for settings in ({"count": 1}, {"shard_size": 1}, {"eval_count": 1}, {"seed": -1}):
                with self.assertRaises(core.Invalid):
                    app.generate(root / "bad", **settings)
            path = corpus / next(name for name, entry in m["files"].items() if entry["split"] == "train")
            path.write_bytes(b"damaged")
            with self.assertRaises(core.Invalid):
                list(app.rows(corpus, m, catalog, cues, "train"))
            (root / "incomplete").mkdir()
            with self.assertRaises((FileNotFoundError, core.Invalid)):
                app.load(root / "incomplete")

    def test_sqlite_rollback_does_not_approve_partial_candidates(self):
        with tempfile.TemporaryDirectory() as directory:
            index = app.Unique(Path(directory) / "index.sqlite3")
            try:
                item = {"kind": "fact", "subject": "patient", "predicate": "mycin_observation", "value": "fever",
                        "polarity": "affirmed", "certainty": "certain", "time": "current", "start": 0, "end": 5}
                row = {"text": "fever", "split": "train", "items": [item]}
                self.assertTrue(index.accept(row))
                self.assertFalse(index.accept(row))
                other = {"text": "fever;", "split": "test", "items": [item]}
                self.assertFalse(index.accept(other))
                self.assertEqual(index.counts(), {"distinct_notes": 1, "distinct_clauses": 1})
            finally:
                index.close()


if __name__ == "__main__":
    unittest.main()
