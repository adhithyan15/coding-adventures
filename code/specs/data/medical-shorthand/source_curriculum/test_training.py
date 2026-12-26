"""Actual updates, exact optimizer continuation and complete-source selection."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

import core
from source_synth import app as original, train as previous
from . import app, train


class TrainingTests(unittest.TestCase):
    def test_actual_full_pass_and_exact_continuation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original.generate(root / "data", count=128, eval_count=16, seed=171)
            baseline = app.HERE.parent / "evidence/mycin-session-v1/reader"
            previous.train(root / "data", root / "prior", baseline, steps=1, batch_size=2,
                           checkpoint_every=1, allow_assistant_synthetic=True)
            app.generate(root / "data", root / "targets", count=16, eval_count=16, seed=337)
            args = (root / "data", root / "targets", root / "prior", root / "prior/student")
            opts = {"batch_size": 2, "tail_count": 16, "seed": 13, "checkpoint_every": 2,
                    "allow_assistant_synthetic": True}
            full = train.train(*args, root / "full", **opts)
            self.assertEqual(full["stage"], "complete")
            self.assertEqual(full["exposure"]["original_unique"], 128)
            self.assertEqual(full["exposure"]["target_unique"], 16)
            self.assertTrue(full["selected_checkpoint"]["exposure"]["eligible"])
            self.assertEqual(full["run_config"]["plan"]["steps"], 80)
            self.assertEqual(full["comparisons"]["fresh_test:new"]["raw"]["records"], 16)
            paused = train.train(*args, root / "paused", **opts, stop_after=2)
            self.assertEqual(paused["stage"], "paused_before_final_selection")
            self.assertNotIn("comparisons", paused)
            candidates = []
            for entry in full["checkpoints"]:
                path = root / "full" / entry["path"]
                saved = json.loads((path / "state.json").read_bytes())
                if (72 < entry["step"] < 80 and saved["selection_best"] is not None
                        and saved["selection_best"]["step"] < entry["step"]
                        and saved["selection_best"]["dev"]["f1"] > entry["dev"]["f1"]):
                    candidates.append(path)
            self.assertTrue(candidates, "fixture must resume after a strictly worse eligible checkpoint")
            checkpoint = candidates[0]
            resumed = train.train(*args, root / "resumed", **opts, resume=checkpoint)
            self.assertEqual(resumed["continuation"]["kind"], "exact_optimizer_continuation")
            self.assertTrue((root / "resumed/resume-best/manifest.json").is_file())
            for filename in ("weights.npz", "optimizer.npz"):
                self.assertEqual((root / "full/step-000000080" / filename).read_bytes(),
                                 (root / "resumed/step-000000080" / filename).read_bytes())
            self.assertEqual(full["selected_checkpoint"]["weights_sha256"], resumed["selected_checkpoint"]["weights_sha256"])
            self.assertEqual(full["comparisons"]["fresh_test:new"]["grounded"], resumed["comparisons"]["fresh_test:new"]["grounded"])
            with self.assertRaises(core.Invalid):
                train.train(*args, root / "bad-cadence", **{**opts, "checkpoint_every": 3}, resume=checkpoint)
            state = json.loads((checkpoint / "state.json").read_bytes())
            bad = copy.deepcopy(state)
            bad["step"] = True
            (checkpoint / "state.json").write_bytes(core.canonical(bad))
            with self.assertRaises(core.Invalid):
                train.train(*args, root / "bad-resume", **opts, resume=checkpoint)
            with self.assertRaises(core.Invalid):
                train.train(*args, root / "not-authorized")
            for kwargs in ({"checkpoint_every": 0}, {"stop_after": False}):
                with self.assertRaises(core.Invalid):
                    train.train(*args, root / "bad-options", allow_assistant_synthetic=True, **kwargs)

    def test_selection_keeps_earlier_better_eligible_ancestor(self):
        def candidate(f1, eligible=True):
            return {"dev": {"f1": f1, "exact_record_accuracy": f1, "precision": f1}, "exposure": {"eligible": eligible}}
        earlier = candidate(.9)
        for c in (candidate(.8), candidate(.85), candidate(.9), candidate(.99, False)):
            self.assertFalse(train.better(earlier, c))
        self.assertTrue(train.better(earlier, candidate(.95)))

    def test_bounded_numeric_restore_and_cache_validation(self):
        import jax
        template = {"counter": np.array(0, dtype=np.int32), "moment": np.zeros((2, 3), dtype=np.float32)}
        value = {"counter": np.array(2, dtype=np.int32), "moment": np.ones((2, 3), dtype=np.float32)}
        raw = train.state_bytes(value, jax)
        restored = train.restore_state(raw, template, 2, jax)
        np.testing.assert_array_equal(restored["moment"], value["moment"])
        for wrong in (template, {**value, "moment": np.ones(7, dtype=np.float32)},
                      {**value, "moment": np.full((2, 3), np.nan, dtype=np.float32)}):
            with self.assertRaises(core.Invalid):
                train.restore_state(train.state_bytes(wrong, jax), template, 2, jax)
        with self.assertRaises(core.Invalid):
            train.restore_state(b"x" * (64 * 1024 * 1024 + 1), template, 2, jax)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "x.npy"
            mapped = previous.mapped_array(path, (128, 128))
            mapped[:] = 1
            mapped.flush()
            identity = original.file_hash(path)
            self.assertFalse(train.checked_map(path, (128, 128), identity).flags.writeable)
            with self.assertRaises(core.Invalid):
                train.checked_map(path, (129, 128), identity)
            with self.assertRaises(core.Invalid):
                train.checked_map(path, (128, 128), "0" * 64)
