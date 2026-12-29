"""script_module.py: the array compiles and holds the input; refusals.

python3 -I interp/test_script_module.py     (needs a C compiler, `cc`)
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("sm", HERE / "script_module.py")
sm = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sm)

CHECK = """
#include <assert.h>
#include <stdio.h>
#include <stdint.h>
#include "p.h"
int main(void) {
  assert(((uintptr_t)prog & 3u) == 0);
  assert(sizeof prog == prog_len + EXTRA);
  fwrite(prog, 1, sizeof prog, stdout);
  return 0;
}
"""


class ScriptModule(unittest.TestCase):
    @unittest.skipUnless(shutil.which("cc"), "needs cc")
    def test_the_array_holds_the_input(self):
        for data, text in ((b"return 1\n" * 7, True), (bytes(range(256)), False)):
            with self.subTest(text=text), tempfile.TemporaryDirectory() as d:
                root = Path(d)
                (root / "in").write_bytes(data)
                argv = ["x", str(root / "in"), str(root / "p.h"), "prog"]
                self.assertEqual(sm.main(argv + ["--text"] * text), 0)
                (root / "c.c").write_text(CHECK)
                cc = ["cc", "-Wall", "-Werror", f"-DEXTRA={int(text)}"]
                cc += ["-o", str(root / "c"), str(root / "c.c")]
                subprocess.run(cc, check=True, timeout=60)
                got = subprocess.run(
                    [str(root / "c")], capture_output=True, check=True, timeout=60
                ).stdout
                self.assertEqual(got, data + b"\0" * text)

    def test_what_is_refused_writes_no_header(self):
        cases = [
            (b"", "prog", False),
            (b"x" * (sm.MAX_BYTES + 1), "prog", False),
            (b"a\0b", "prog", True),
            (b"\xff", "prog", True),
            (b"x", "1prog", False),
            (b"x", "p g", False),
        ]
        for data, name, text in cases:
            with (
                self.subTest(name=name, n=len(data)),
                tempfile.TemporaryDirectory() as d,
            ):
                root = Path(d)
                (root / "in").write_bytes(data)
                argv = ["x", str(root / "in"), str(root / "p.h"), name]
                with contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(sm.main(argv + ["--text"] * text), 1)
                self.assertFalse((root / "p.h").exists())


if __name__ == "__main__":
    unittest.main()
