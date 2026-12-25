"""Actual shard→signed cache→CPU gradient→checkpoint→held-out evaluation."""
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

import core
from . import app, train


class TrainingTests(unittest.TestCase):
    def test_actual_gradient_and_numeric_cache(self):
        parent = app.HERE.parent / "evidence/mycin-session-v1/reader"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app.generate(root / "data", count=512, eval_count=16, shard_size=128, seed=612)
            report = train.train(root / "data", root / "train", parent, steps=1, batch_size=2, checkpoint_every=1,
                                 allow_assistant_synthetic=True)
            self.assertEqual(report["examples_seen"], 2)
            self.assertEqual(report["distinct_examples_seen"], 2)
            self.assertEqual(report["selected_checkpoint"]["step"], 1)
            self.assertEqual(report["raw_test"]["records"], 16)
            self.assertEqual(report["cpu_grounded_test"]["records"], 16)
            labels = np.lib.format.open_memmap(root / "train/cache/bio.npy", mode="r")
            self.assertEqual(labels.dtype, np.dtype(np.int16))
            self.assertTrue(np.any(labels == -1))
            self.assertFalse(labels.flags.writeable)
            self.assertEqual(json.loads((root / "train/report.json").read_bytes()), report)
            for options in ({}, {"allow_assistant_synthetic": True, "steps": 0},
                            {"allow_assistant_synthetic": True, "batch_size": 129}):
                with self.assertRaises(core.Invalid):
                    train.train(root / "data", root / "bad", parent, **options)


if __name__ == "__main__":
    unittest.main()
