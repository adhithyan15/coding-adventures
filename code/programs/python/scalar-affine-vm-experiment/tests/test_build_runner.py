"""BUILD front-door contract for the local source-test controller."""

from pathlib import Path
import unittest


APP_ROOT = Path(__file__).resolve().parents[1]


class BuildRunnerTests(unittest.TestCase):
    def test_both_platform_fronts_use_the_revision_initializing_runner(self) -> None:
        for name in ("BUILD", "BUILD_windows"):
            with self.subTest(front=name):
                content = (APP_ROOT / name).read_text(encoding="utf-8")
                self.assertIn(
                    "tests/run_tests.py",
                    content,
                    f"{name} must initialize the exact local source revision before discovery",
                )


if __name__ == "__main__":
    unittest.main()
