from __future__ import annotations

import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from shutil import which

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "code/scripts"))
import ocaml_toolchain_lock as toolchain


WORKFLOW = ROOT / ".github/workflows/ci.yml"
PROBE_INVOCATION = re.compile(
    r"(?m)^[ ]*opam exec -- bash -s <<'OCAML_MINGW_PROBE'\n"
    r".*?\nOCAML_MINGW_PROBE$",
    re.DOTALL,
)


class OcamlWindowsBootstrapProbeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        build = toolchain._extract_workflow_job(
            WORKFLOW.read_text(encoding="utf-8"), "build"
        )
        steps = toolchain._steps_by_name(build, "build")
        cls.run_text = steps["Require reviewed OCaml bootstrap"]["run"]
        match = PROBE_INVOCATION.search(cls.run_text)
        if match is None:
            raise AssertionError("Windows MinGW probe must be passed on stdin")
        cls.probe_command = match.group(0)

    def _run_probe(
        self, *, failure: str | None = None
    ) -> tuple[subprocess.CompletedProcess[str], Path]:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bin_dir = root / "shim bin"
            temp_dir = root / "temporary files with spaces"
            bin_dir.mkdir()
            temp_dir.mkdir()
            created_log = root / "created-temp-path"
            archive_log = root / "archive-was-written"
            self._write(
                bin_dir / "opam",
                """#!/bin/bash
set -euo pipefail
[[ "$#" == 4 && "$1" == exec && "$2" == -- && "$3" == bash && "$4" == -s ]]
exec bash -s
""",
            )
            self._write(
                bin_dir / "cmd.exe",
                """#!/bin/bash
set -euo pipefail
[[ "$*" == "/c where x86_64-w64-mingw32-gcc" ]]
""",
            )
            self._write(
                bin_dir / "x86_64-w64-mingw32-gcc",
                """#!/bin/bash
set -euo pipefail
if [[ "${1-}" == -dumpmachine ]]; then
  printf '%s\\n' x86_64-w64-mingw32
  exit 0
fi
[[ "${1-}" == -c ]]
if [[ "${FAIL_PROBE-}" == gcc ]]; then exit 23; fi
[[ "$#" == 4 && -s "$2" && "$3" == -o ]]
grep -Fq 'int ocaml_toolchain_probe(void) { return 0; }' "$2"
printf object > "$4"
""",
            )
            self._write(
                bin_dir / "x86_64-w64-mingw32-ar",
                """#!/bin/bash
set -euo pipefail
if [[ "${1-}" == --version ]]; then echo 'GNU ar test shim'; exit 0; fi
[[ "${1-}" == rcs ]]
if [[ "${FAIL_PROBE-}" == ar ]]; then exit 25; fi
[[ "$#" == 3 && -s "$3" ]]
printf archive > "$2"
printf '%s\\n' "$2" > "$PROBE_ARCHIVE_LOG"
""",
            )
            real_mktemp = which("mktemp")
            if real_mktemp is None:
                self.skipTest("mktemp is required to exercise the probe")
            self._write(
                bin_dir / "mktemp",
                f"""#!/bin/bash
set -euo pipefail
dir=$("{real_mktemp}" -d "$TMPDIR/ocaml probe.XXXXXX")
printf '%s\\n' "$dir" > "$PROBE_TEMP_LOG"
printf '%s\\n' "$dir"
""",
            )

            env = os.environ.copy()
            env.update(
                {
                    "PATH": f"{bin_dir}{os.pathsep}{env['PATH']}",
                    "TMPDIR": str(temp_dir),
                    "PROBE_TEMP_LOG": str(created_log),
                    "PROBE_ARCHIVE_LOG": str(archive_log),
                }
            )
            if failure is not None:
                env["FAIL_PROBE"] = failure
            result = subprocess.run(
                ["bash", "-c", self.probe_command],
                cwd=ROOT,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            path = (
                Path(created_log.read_text(encoding="utf-8").strip())
                if created_log.exists()
                else Path()
            )
            self.assertFalse(path.exists(), result.stderr)
            if failure is None:
                self.assertTrue(archive_log.exists())
            else:
                self.assertFalse(archive_log.exists())
            return result, path

    @staticmethod
    def _write(path: Path, content: str) -> None:
        path.write_text(content, encoding="utf-8")
        path.chmod(0o755)

    def test_workflow_passes_probe_source_over_stdin(self) -> None:
        self.assertEqual(
            "opam exec -- bash -s <<'OCAML_MINGW_PROBE'",
            self.probe_command.splitlines()[0].strip(),
        )
        self.assertNotIn("opam exec -- bash -c", self.run_text)
        self.assertIn('trap \'rm -rf -- "$tmpdir"\' EXIT', self.probe_command)
        self.assertIn("x86_64-w64-mingw32-gcc -c", self.probe_command)
        self.assertIn("x86_64-w64-mingw32-ar rcs", self.probe_command)

    def test_probe_succeeds_and_cleans_a_spaced_temporary_path(self) -> None:
        result, path = self._run_probe()
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("temporary files with spaces", str(path))

    def test_probe_failures_propagate_and_clean_temporary_path(self) -> None:
        for failure in ("gcc", "ar"):
            with self.subTest(failure=failure):
                result, path = self._run_probe(failure=failure)
                self.assertNotEqual(0, result.returncode)
                self.assertIn("temporary files with spaces", str(path))


if __name__ == "__main__":
    unittest.main()
