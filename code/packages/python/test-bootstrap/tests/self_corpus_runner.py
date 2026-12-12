"""Standalone TAP v14 runner for the ``test-bootstrap-v1`` self-corpus (TF01 §4, §6).

Invoked directly by ``BUILD`` and ``BUILD_windows`` both normally (must exit 0)
and under ``warrant_negctl.py -- ... --sabotage always-pass`` (must exit 1 and
emit ``not ok`` lines for every expected-fail ``deep_equal`` / ``error_is``
record).
"""

from __future__ import annotations

import sys
from pathlib import Path


def _repo_root() -> Path:
    for parent in Path(__file__).resolve().parents:
        if (parent / "code/specs/fixtures/test-bootstrap-v1/cases.tfv").is_file():
            return parent
    raise FileNotFoundError(
        "repository root with test-bootstrap-v1/cases.tfv not found"
    )


def main(argv: list[str] | None = None) -> int:
    pkg_src = Path(__file__).resolve().parents[1] / "src"
    if str(pkg_src) not in sys.path:
        sys.path.insert(0, str(pkg_src))

    from coding_adventures_test_bootstrap.harness import run_main
    from coding_adventures_test_bootstrap.self_corpus import build_self_corpus_suite
    from coding_adventures_test_bootstrap.tfv import TfvError, parse_tfv_file

    fixture_path = _repo_root() / "code/specs/fixtures/test-bootstrap-v1/cases.tfv"
    try:
        tfv_text = fixture_path.read_text(encoding="utf-8")
        records = parse_tfv_file(tfv_text)
    except (OSError, TfvError) as exc:
        sys.stderr.write(f"test-bootstrap-v1/cases.tfv failed to load: {exc}\n")
        return 1

    suite = build_self_corpus_suite(records)
    return run_main(suite, argv=argv)


if __name__ == "__main__":
    raise SystemExit(main())
