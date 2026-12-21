"""A software update during a long call must invalidate the loaded binding."""
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import core
from .test_assets import SOURCES, spec


class BindingTests(unittest.TestCase):
    def test_update_to_copied_compiler_is_refused_before_install(self):
        # Only an isolated application copy changes. No module/global mutation,
        # monkey patch, or edit to the repository's running implementation.
        with tempfile.TemporaryDirectory() as directory:
            app = Path(directory)
            original = Path(__file__).resolve().parent.parent
            for name in ("core.py", "runtime.py"):
                shutil.copyfile(original / name, app / name)
            pointer = app / "pointer"
            pointer.mkdir()
            for name in ("__init__.py", "assets.py", "rulebook.py", "runner.py", "limits.py", "contract.py"):
                shutil.copyfile(original / "pointer" / name, pointer / name)
            (app / "spec.json").write_bytes(core.canonical(spec()))
            (app / "source.json").write_text(json.dumps({k: v.decode() for k, v in SOURCES.items()}))
            script = """
import json
from pathlib import Path
import core
from pointer.assets import Store
store = Store(Path('cas'))
path = Path('pointer/rulebook.py')
path.write_bytes(path.read_bytes() + b'\\n# Simulated local software update.\\n')
try:
    store.install(json.loads(Path('spec.json').read_bytes()),
                  {k: v.encode() for k,v in json.loads(Path('source.json').read_bytes()).items()}, {})
except core.Invalid:
    assert not list(store.objects.iterdir())
    print('update_refused')
else:
    raise AssertionError('stale loaded compiler was accepted')
"""
            result = subprocess.run([sys.executable, "-c", script], cwd=app, capture_output=True, check=True, timeout=30)
            self.assertEqual(result.stdout, b"update_refused\n")


if __name__ == "__main__":
    unittest.main()
