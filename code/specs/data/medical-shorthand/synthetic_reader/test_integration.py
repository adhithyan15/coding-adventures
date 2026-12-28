"""Actual gradient→CAS reader→normalization→native proof→offline replay.

One gradient step checks composition/identity, not accuracy. Native binaries
are required: missing tools fail rather than silently skipping the test.
"""
import json
import tempfile
import unittest
from pathlib import Path

from runtime import Native
from .app import generate
from .demo import demonstrate
from .train import train


class NativePipelineTests(unittest.TestCase):
    def test_actual_cas_reader_and_native_replay(self):
        binaries = Path(__file__).resolve().parents[4] / "packages/rust/target/debug"
        native = Native(binaries / "adj-lang-cli", binaries / "adj-verify")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            generate(root / "data", count=512, eval_count=16, seed=2701)
            train(root / "data", root / "train", allow_assistant_synthetic=True,
                  steps=1, batch_size=2, width=16, checkpoint_every=1)
            summary = demonstrate(root / "data", root / "train/student", root / "demo", native,
                                  count=1, cpu_aliases=True)
            record = json.loads((root / "demo/case-000/record.json").read_bytes())
            reader = json.loads((root / "demo/cas/objects" / summary["reader"]).read_bytes())
            self.assertEqual(reader["weights"], record["producer"]["weights_sha256"])
            self.assertEqual(summary["reference_output_substitutions"], 0)
            self.assertFalse(summary["offline_replay"]["neural_runtime_loaded"])
            self.assertEqual(summary["offline_replay"]["model_calls"], 0)
            self.assertTrue(summary["cpu_alias_grounding"])


if __name__ == "__main__":
    unittest.main()
