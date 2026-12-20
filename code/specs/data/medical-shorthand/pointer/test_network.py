"""Numeric/model-format checks; authored fixtures are ineligible for training."""
import io
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

import numpy as np

import core
from . import experiment as e
from . import network as n
from .contract import schema
from .test_contract import record


class NetworkTests(unittest.TestCase):
    def setUp(self):
        self.row = record()
        self.vocabulary = schema([self.row])
        self.config = n.Config(width=16, layers=1, heads=2, feedforward=32, context=32)
        self.parameters = n.initialize(self.config, self.vocabulary, 117)

    def test_initialization_and_forward_are_deterministic_and_finite(self):
        other = n.initialize(self.config, self.vocabulary, 117)
        for key in other:
            np.testing.assert_array_equal(other[key], self.parameters[key])
        x, _ = n.encode(self.row, self.vocabulary, self.config)
        outputs = n.forward(self.parameters, x[None], self.config)
        self.assertEqual(outputs["bio"].shape, (1, 32, 3))
        self.assertTrue(all(np.isfinite(v).all() for v in outputs.values()))
        self.assertEqual(n.parameter_count(self.config, self.vocabulary), sum(v.size for v in self.parameters.values()))

    def test_numpy_deployment_matches_jax_equations_and_gradient_is_nonzero(self):
        import jax
        import jax.numpy as jnp
        x, y = n.encode(self.row, self.vocabulary, self.config)
        x, y = x[None], {k: v[None] for k, v in y.items()}
        a = n.forward(self.parameters, x, self.config)
        parameters = {k: jnp.asarray(v) for k, v in self.parameters.items()}
        b = n.forward(parameters, jnp.asarray(x), self.config, jnp)
        for key in a:
            np.testing.assert_allclose(a[key], b[key], atol=2e-6, rtol=2e-5)
        initial, gradients = jax.value_and_grad(lambda p: n.loss(p, jnp.asarray(x), y, self.config, jnp))(parameters)
        self.assertGreater(sum(float(jnp.sum(g * g)) for g in gradients.values()), 0)
        updated = {k: p - 0.001 * gradients[k] for k, p in parameters.items()}
        self.assertLess(float(n.loss(updated, x, y, self.config, jnp)), float(initial))

    def test_no_truncation_or_heldout_vocabulary_in_training_encoder(self):
        with self.assertRaises(core.Invalid):
            n.encode(record("x" * 40), self.vocabulary, self.config)
        changed = record()
        changed["items"][0]["value"] = "unseen_concept"
        with self.assertRaises(core.Invalid):
            n.encode(changed, self.vocabulary, self.config)
        for config in (n.Config(width=15), n.Config(layers=0), n.Config(context=2), n.Config(width=True)):
            with self.assertRaises(core.Invalid):
                config.validate()

    def test_numeric_checkpoint_roundtrip_and_tamper_refusal(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "model"
            e.save_student(root, self.parameters, self.config, self.vocabulary, {"fixture": True})
            parameters, config, vocabulary, _ = e.load_student(root)
            self.assertEqual(config, self.config)
            self.assertEqual(vocabulary, self.vocabulary)
            for key in parameters:
                np.testing.assert_array_equal(parameters[key], self.parameters[key])
            with (root / "weights.npz").open("ab") as stream:
                stream.write(b"corruption")
            with self.assertRaises(core.Invalid):
                e.load_student(root)

    def test_wrong_shape_with_recomputed_manifest_is_still_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "model"
            e.save_student(root, self.parameters, self.config, self.vocabulary, {})
            changed = dict(self.parameters, token=np.zeros((2, 2), np.float32))
            buffer = io.BytesIO()
            np.savez(buffer, **changed)
            raw = buffer.getvalue()
            (root / "weights.npz").write_bytes(raw)
            manifest = json.loads((root / "manifest.json").read_bytes())
            manifest["weights_sha256"] = core.digest(raw)
            (root / "manifest.json").write_bytes(core.canonical(manifest))
            with self.assertRaises(core.Invalid):
                e.load_student(root)

    def test_silver_is_opt_in_and_inference_rejects_overlong_inputs(self):
        with self.assertRaises(core.Invalid):
            e.train(Path("not-read"), Path("not-created"))
        with self.assertRaises(core.Invalid):
            e.extract(self.parameters, self.config, self.vocabulary, b"x" * 33, 0)

    def test_numeric_headers_are_checked_before_array_allocation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "model"
            e.save_student(root, self.parameters, self.config, self.vocabulary, {})
            original = (root / "weights.npz").read_bytes()
            output = io.BytesIO()
            header = io.BytesIO()
            np.lib.format.write_array_header_1_0(header, {"descr": "<f4", "fortran_order": False, "shape": (10**12,)})
            with zipfile.ZipFile(io.BytesIO(original)) as old, zipfile.ZipFile(output, "w") as new:
                for member in old.infolist():
                    new.writestr(member.filename, header.getvalue() if member.filename == "token.npy" else old.read(member))
            raw = output.getvalue()
            (root / "weights.npz").write_bytes(raw)
            manifest = json.loads((root / "manifest.json").read_bytes())
            manifest["weights_sha256"] = core.digest(raw)
            (root / "manifest.json").write_bytes(core.canonical(manifest))
            with self.assertRaises(core.Invalid):
                e.load_student(root)


if __name__ == "__main__":
    unittest.main()
