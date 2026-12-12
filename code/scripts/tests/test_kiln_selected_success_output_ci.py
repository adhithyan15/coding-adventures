from __future__ import annotations

import re
import unittest
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parents[3] / ".github" / "workflows" / "ci.yml"


class KilnSelectedSuccessOutputCITests(unittest.TestCase):
    def test_common_matrix_build_command_selects_only_go_build_tool_output(self) -> None:
        workflow = WORKFLOW.read_text(encoding="utf-8")
        marker = "      - name: Build and test affected packages\n"
        self.assertEqual(workflow.count(marker), 1)
        step = workflow.split(marker, 1)[1].split("\n      - name:", 1)[0]

        self.assertRegex(
            step,
            re.compile(
                r"(?m)^\s+-language all \\\n\s+-show-success-output go/programs/build-tool$"
            ),
        )
        self.assertEqual(step.count("-show-success-output"), 1)


if __name__ == "__main__":
    unittest.main()
