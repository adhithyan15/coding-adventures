"""Real adapter gradients, complete coverage and exact optimizer continuation."""
import tempfile
import unittest
from pathlib import Path

import core
from source_curriculum import app as prior, train
from source_synth import app as original, train as initial
from . import app, train as repair_train


class TrainingTests(unittest.TestCase):
    def test_actual_repair_coverage_regressions_and_resume(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original.generate(root / 'base', count=128, eval_count=16, seed=173)
            baseline = app.HERE.parent / 'evidence/mycin-session-v1/reader'
            initial.train(root / 'base', root / 'base-run', baseline, steps=1, batch_size=2,
                          checkpoint_every=1, allow_assistant_synthetic=True)
            prior.generate(root / 'base', root / 'old', count=16, eval_count=16, seed=349)
            app.generate(root / 'base', root / 'old', root / 'new', count=32, eval_count=16, test_count=16, seed=541)
            args = (root / 'base', root / 'new', root / 'base-run', root / 'base-run/student')
            opts = dict(batch_size=2, tail_count=16, seed=17, checkpoint_every=44,
                        allow_assistant_synthetic=True, dataset_adapter=app)
            cli_args = [str(p) for p in args] + [str(root / 'full'), '--batch-size', '2', '--tail-count', '16',
                        '--seed', '17', '--checkpoint-every', '44', '--allow-assistant-synthetic']
            full = repair_train.main(cli_args)
            self.assertEqual(full['stage'], 'complete')
            self.assertEqual(full['last_step'], 96)
            self.assertEqual(full['exposure']['original_unique'], 128)
            self.assertEqual(full['exposure']['target_unique'], 48)
            self.assertTrue(full['selected_exposure']['eligible'])
            self.assertIn('layout_repair/render.py', full['run_config']['code'])
            for endpoint in ('fresh_test', 'exposed_old_test', 'exposed_target_dev', 'exposed_target_test'):
                self.assertEqual(full['comparisons'][endpoint + ':new']['raw']['records'], 16)
                self.assertEqual(full['comparisons'][endpoint + ':parent']['grounded']['records'], 16)
            resumed = train.train(*args, root / 'resumed', **opts, resume=root / 'full/step-000000088')
            for name in ('weights.npz', 'optimizer.npz'):
                self.assertEqual((root / 'full/step-000000096' / name).read_bytes(),
                                 (root / 'resumed/step-000000096' / name).read_bytes())
            self.assertEqual(full['selected_checkpoint']['weights_sha256'], resumed['selected_checkpoint']['weights_sha256'])
            self.assertEqual(full['comparisons']['exposed_target_dev:new']['grounded'],
                             resumed['comparisons']['exposed_target_dev:new']['grounded'])
            with self.assertRaises(core.Invalid):
                train.train(*args, root / 'missing-adapter', **{k: v for k, v in opts.items() if k != 'dataset_adapter'})
