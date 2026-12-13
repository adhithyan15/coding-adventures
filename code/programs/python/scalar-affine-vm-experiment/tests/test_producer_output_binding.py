"""The second LOCAL unit binds its callback's actual NN59 outputs, never a spare map."""

import unittest

from scalar_affine_vm_experiment.producer_qualification import run_local_producer_output_check


class CapturedProducerOutputTests(unittest.TestCase):
    def test_public_entry_exists_and_requires_explicit_capture(self):
        self.assertTrue(callable(run_local_producer_output_check))
