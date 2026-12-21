"""Small real gradient/checkpoint test; no optimizer fake or monkey patch."""
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

import core
from pointer.experiment import load_student
from pointer.network import initialize
from .app import generate
from .train import train


class TrainingTests(unittest.TestCase):
    def test_opt_in_and_settings_fail_before_paths_are_opened(self):
        with self.assertRaises(core.Invalid):
            train(Path("not-read"), Path("not-created"))
        with self.assertRaises(core.Invalid):
            train(Path("not-read"), Path("not-created"), allow_assistant_synthetic=True, steps=0)

    def test_actual_gradient_update_and_numeric_roundtrip(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            generate(root / "data", count=256, eval_count=16, seed=813)
            report = train(root / "data", root / "run", allow_assistant_synthetic=True,
                           steps=1, batch_size=2, width=16, checkpoint_every=1)
            parameters, config, vocabulary, manifest = load_student(root / "run/student")
            initial = initialize(config, vocabulary, 4919)
            self.assertFalse(np.array_equal(parameters["bio_w"], initial["bio_w"]))
            self.assertEqual(manifest["training"]["tier"], "assistant_synthetic_unreviewed")
            self.assertEqual(report["test"]["records"], 16)
            self.assertTrue(all("CPU" in d.upper() for d in report["devices"]))
            self.assertTrue((root / "run/step-000000001/weights.npz").exists())
            predictions = json.loads((root / "run/test-predictions.json").read_bytes())
            self.assertEqual(len(predictions), 16)
            self.assertTrue(all(p["score"]["byte_valid"] for p in predictions))
            updated = train(root / "data", root / "update", allow_assistant_synthetic=True,
                            steps=1, batch_size=2, width=16, checkpoint_every=1,
                            initial_student=root / "run/student")
            self.assertEqual(updated["initialization"]["parent_weights_sha256"], manifest["weights_sha256"])
            self.assertEqual(updated["initialization"]["kind"], "local_student_update")


if __name__ == "__main__":
    unittest.main()
