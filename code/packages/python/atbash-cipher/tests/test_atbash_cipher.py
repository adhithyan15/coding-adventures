"""Tests for atbash-cipher."""

from __future__ import annotations

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from atbash_cipher import __version__


class TestVersion:
    """Verify the package is importable and has a version."""

    def test_version_exists(self) -> None:
        assert __version__ == "0.1.0"


def register(suite: Suite) -> None:
    """Register version tests on ``suite``."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            TestVersion().test_version_exists()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    suite.add("atbash_cipher/TestVersion.test_version_exists", _run)


if __name__ == "__main__":
    s = Suite()
    register(s)
    raise SystemExit(run_main(s))
