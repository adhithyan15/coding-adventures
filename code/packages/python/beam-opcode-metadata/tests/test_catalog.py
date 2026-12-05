from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from beam_opcode_metadata import (
    OTP_24_PROFILE,
    OTP_28_PROFILE,
    OTP_29_PROFILE,
    get_profile,
)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def test_profile_opcode_boundaries() -> None:
    assert OTP_24_PROFILE.max_external_opcode == 176
    assert OTP_28_PROFILE.max_external_opcode == 184
    assert OTP_29_PROFILE.max_external_opcode == 191
    assert OTP_28_PROFILE.opcode_by_number(184).name == "debug_line"
    assert OTP_29_PROFILE.opcode_by_number(191).name == "get_record_field"


def test_profile_name_lookup() -> None:
    profile = get_profile("otp28")
    assert profile.opcode_by_name("move").number == 64
    assert profile.supports_opcode(64) is True
    assert profile.supports_opcode(185) is False


def build_suite() -> Suite:
    """Register all beam-opcode-metadata tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for fn in (
        test_profile_opcode_boundaries,
        test_profile_name_lookup,
    ):
        suite.add(f"beam-opcode-metadata/{fn.__name__}", _wrap(fn))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
