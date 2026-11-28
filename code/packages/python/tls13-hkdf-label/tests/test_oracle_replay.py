"""Keep the independent candidate oracle replay separate from API replay."""

import subprocess
import sys
from pathlib import Path

ORACLE = (
    Path(__file__).parents[3]
    / "rust"
    / "tls13-hkdf-label"
    / "tests"
    / "fixtures"
    / "hkdf_label_oracle.py"
)


def test_independent_candidate_oracle_replays_canonical_corpus() -> None:
    """Run the standalone stdlib oracle; it never imports the package API."""
    result = subprocess.run(
        [sys.executable, str(ORACLE), "--check"],
        check=False,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr
