"""Completion contract controls on isolated fixture receipts; zero model calls."""
import json
import tempfile
import unittest
from pathlib import Path

from worker_completion_v2 import check_code, wait_dependencies

WORK = Path('/workspace/medical-extractor-design')


class CompletionTests(unittest.TestCase):
    def test_success_nonzero_missing_mutation_paths_and_role(self):
        with tempfile.TemporaryDirectory(prefix='completion-fixture-', dir=WORK) as directory:
            root = Path(directory)
            receipt = root / 'layout-worker-train-v2-attempt1.json'
            status = root / 'layout-worker-train-v2-attempt1.exit'
            data = {'task': 'train', 'attempt': 1, 'supervisor_pid': 1001, 'launcher_sha256': 'a' * 64,
                    'exit_status_file': str(status), 'log': str(root / 'layout-repair-training-v2.log'),
                    'resources': str(root / 'layout-repair-training-v2.resources'),
                    'command': [str(root / '.tools/pointer-venv/bin/python'), '-u', '-m', 'layout_repair.train']}

            def save(value):
                receipt.write_text(json.dumps(value))

            save(data)
            status.write_bytes(b'0\n')
            result = wait_dependencies(root, [receipt], {'train'}, {'a' * 64}, process_alive=lambda _: False)
            self.assertEqual(result[0]['waiter_sha256'], check_code())
            for value in (b'1\n', b'137\n', b'0\\n'):
                status.write_bytes(value)
                with self.assertRaises(RuntimeError):
                    wait_dependencies(root, [receipt], {'train'}, {'a' * 64}, process_alive=lambda _: False)
            status.unlink()
            with self.assertRaisesRegex(RuntimeError, 'without a successful completion'):
                wait_dependencies(root, [receipt], {'train'}, {'a' * 64}, process_alive=lambda _: False)

            def complete(_):
                status.write_bytes(b'0\n')

            self.assertEqual(wait_dependencies(root, [receipt], {'train'}, {'a' * 64},
                                               process_alive=lambda _: True, pause=complete)[0]['task'], 'train')
            for key, value in (('launcher_sha256', 'b' * 64), ('task', 'finish'), ('attempt', True),
                               ('resources', '/outside/root'), ('command', ['ignored'])):
                save({**data, key: value})
                with self.assertRaises(RuntimeError):
                    wait_dependencies(root, [receipt], {'train'}, {'a' * 64})
            save(data)
            with self.assertRaises(RuntimeError):
                wait_dependencies(root, [receipt, receipt], {'train'}, {'a' * 64})
            status.unlink()

            def mutate(_):
                save({**data, 'changed': True})
                status.write_bytes(b'0\n')

            with self.assertRaisesRegex(RuntimeError, 'receipt changed'):
                wait_dependencies(root, [receipt], {'train'}, {'a' * 64}, process_alive=lambda _: True, pause=mutate)
            receipt.write_bytes(b'x' * 16385)
            with self.assertRaisesRegex(RuntimeError, 'exceeds budget'):
                wait_dependencies(root, [receipt], {'train'}, {'a' * 64})

    def test_actual_completed_preparation_receipts(self):
        receipts = [WORK / f'layout-worker-{name}-v2-attempt2.json' for name in ('generate', 'threshold')]
        result = wait_dependencies(WORK, receipts, {'generate', 'threshold'},
                                   {'b21a343a8e50bf130cf570f927624e5347a3a4eaa161db081916e31cf6c2d7c9'})
        self.assertEqual({r['task'] for r in result}, {'generate', 'threshold'})


if __name__ == '__main__':
    unittest.main()
