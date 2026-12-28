"""Check byte meaning, targeted invariants and cross-corpus isolation."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

import core
from source_synth import app as original
from source_synth.render import semantic_split
from . import app, render, schedule


class DataTests(unittest.TestCase):
    def test_targeted_states_bytes_and_plausibility(self):
        catalog = json.loads((original.HERE / "catalog.json").read_bytes())
        axes, kinds, negative_values = set(), set(), 0
        for split in ("train", "dev", "test"):
            for i in range(256):
                row = render.record(catalog, split, i, 432)
                self.assertLessEqual(len(row["text"].encode()), 128)
                axes.add(row["axis"])
                for item in row["items"]:
                    kinds.add(item["kind"])
                    self.assertNotIn("age_band", item["value"])
                    self.assertEqual(row["text"].encode()[item["start"]:item["end"]].decode().encode(),
                                     row["text"].encode()[item["start"]:item["end"]])
                    if item["value"].endswith("_requested"):
                        self.assertEqual(item["kind"], "query")
                    if item["value"].endswith(("_negative", "_absent", "_none_seen", "_normal")):
                        self.assertNotEqual(item["polarity"], "denied")
                        negative_values += 1
        self.assertEqual(axes, set(render.AXES))
        self.assertEqual(kinds, {"fact", "uncertainty", "query"})
        self.assertGreater(negative_values, 10)
        for args in ((catalog, "bogus", 0, 3), (catalog, "train", -1, 3)):
            with self.assertRaises(core.Invalid):
                render.record(*args)

    def test_complete_permutation_and_balanced_rehearsal(self):
        order, info = schedule.plan(np, 128, 64, 32, 2, 91)
        self.assertEqual(set(map(int, order[:192])), set(range(192)))
        self.assertEqual(len(order), 224)
        self.assertFalse(schedule.exposure(np, order, 190, 128, 64)["eligible"])
        at_coverage = schedule.exposure(np, order, 192, 128, 64)
        self.assertTrue(at_coverage["eligible"])
        self.assertEqual(at_coverage["complete_original_passes"], 1)
        self.assertEqual(at_coverage["complete_target_passes"], 1)
        final = schedule.exposure(np, order, 224, 128, 64)
        self.assertEqual((final["original_draws"], final["target_draws"]), (144, 80))
        self.assertEqual(info["coverage_step"], 96)
        self.assertEqual(info["order_sha256"], schedule.plan(np, 128, 64, 32, 2, 91)[1]["order_sha256"])
        for args in ((128, 64, 33, 2, 91), (128, 64, 256, 2, 91), (True, 64, 32, 2, 91)):
            with self.assertRaises(core.Invalid):
                schedule.plan(np, *args)

    def test_sharded_generation_replay_and_corruption(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original.generate(root / "original", count=128, eval_count=16, seed=723)
            manifest = app.generate(root / "original", root / "targets", count=64, eval_count=16, seed=912)
            loaded, catalog, cues = app.load(root / "targets", root / "original")
            self.assertEqual(loaded, manifest)
            for split, count in (("train", 64), ("dev", 16), ("test", 16)):
                rows = list(app.rows(root / "targets", loaded, catalog, cues, split))
                self.assertEqual(len(rows), count)
                self.assertTrue(all(semantic_split(r["items"]) == split for r in rows))
            bad = copy.deepcopy(manifest)
            bad["base_manifest_sha256"] = "0" * 64
            with self.assertRaises(core.Invalid):
                app.load(root / "targets", root / "original", manifest_raw=core.canonical(bad))
            bad = copy.deepcopy(manifest)
            name = next(n for n in bad["files"] if n.startswith("train_"))
            bad["files"]["../" + name] = bad["files"].pop(name)
            with self.assertRaises(core.Invalid):
                app.load(root / "targets", root / "original", manifest_raw=core.canonical(bad))
            shard = root / "targets" / name
            shard.write_bytes(shard.read_bytes()[:-1])
            with self.assertRaises(core.Invalid):
                list(app.rows(root / "targets", loaded, catalog, cues, "train"))
            with self.assertRaises(FileExistsError):
                app.generate(root / "original", root / "targets", count=64, eval_count=16)
            with self.assertRaises(core.Invalid):
                app.generate(root / "original", root / "other", count=True)
