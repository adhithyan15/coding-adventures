"""Argon2id test suite — mirrors RFC 9106 §5 and parameter-edge vectors."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from functools import partial

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    run_main,
)

from coding_adventures_argon2id import argon2id, argon2id_hex

# --- Harness adapters -------------------------------------------------------


@contextmanager
def _raises(
    exc_type: type[BaseException], *, match: str | None = None
) -> Iterator[None]:
    """Assert that the enclosed block raises ``exc_type`` (matching ``match``)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {str(exc)!r} did not match {match!r}"
            ) from exc
        return
    raise AssertionError(f"expected {exc_type.__name__} to be raised")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


# --- RFC 9106 §5.3 canonical test vector -----------------------------------

RFC_PASSWORD = b"\x01" * 32
RFC_SALT = b"\x02" * 16
RFC_KEY = b"\x03" * 8
RFC_AD = b"\x04" * 12
RFC_PARAMS = dict(time_cost=3, memory_cost=32, parallelism=4, tag_length=32)
RFC_EXPECTED = bytes.fromhex(
    "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
)


def test_rfc_9106_vector() -> None:
    """The RFC 9106 §5.3 test vector is the gold standard."""
    tag = argon2id(
        RFC_PASSWORD,
        RFC_SALT,
        key=RFC_KEY,
        associated_data=RFC_AD,
        **RFC_PARAMS,
    )
    assert tag == RFC_EXPECTED


def test_hex_form_matches_bytes_form() -> None:
    tag = argon2id(RFC_PASSWORD, RFC_SALT, **RFC_PARAMS)
    tag_hex = argon2id_hex(RFC_PASSWORD, RFC_SALT, **RFC_PARAMS)
    assert tag_hex == tag.hex()


# --- Parameter validation ---------------------------------------------------


def test_short_salt_rejected() -> None:
    with _raises(ValueError, match="salt"):
        argon2id(b"pw", b"short", 1, 8, 1, 32)


def test_tag_length_too_small_rejected() -> None:
    with _raises(ValueError, match="tag_length"):
        argon2id(b"pw", b"saltsalt", 1, 8, 1, 3)


def test_memory_below_minimum_rejected() -> None:
    with _raises(ValueError, match="memory_cost"):
        argon2id(b"pw", b"saltsalt", 1, 1, 1, 32)


def test_zero_time_cost_rejected() -> None:
    with _raises(ValueError, match="time_cost"):
        argon2id(b"pw", b"saltsalt", 0, 8, 1, 32)


def test_zero_parallelism_rejected() -> None:
    with _raises(ValueError, match="parallelism"):
        argon2id(b"pw", b"saltsalt", 1, 8, 0, 32)


def test_unsupported_version_rejected() -> None:
    with _raises(ValueError, match="Argon2 v1.3"):
        argon2id(b"pw", b"saltsalt", 1, 8, 1, 32, version=0x10)


def test_non_bytes_password_rejected() -> None:
    with _raises(TypeError, match="password"):
        argon2id("not bytes", b"saltsalt", 1, 8, 1, 32)  # type: ignore[arg-type]


# --- Small deterministic sanity checks -------------------------------------
#
# These vectors are for behaviour parity: if you change the
# implementation, verify the byte values stay stable.  They will
# additionally be cross-validated against the PHC reference
# implementation once the shared KAT file lands.


def test_single_lane_minimum_memory_deterministic() -> None:
    tag_a = argon2id(b"password", b"somesalt", 1, 8, 1, 32)
    tag_b = argon2id(b"password", b"somesalt", 1, 8, 1, 32)
    assert tag_a == tag_b
    assert len(tag_a) == 32


def test_different_passwords_differ() -> None:
    tag_a = argon2id(b"password1", b"somesalt", 1, 8, 1, 32)
    tag_b = argon2id(b"password2", b"somesalt", 1, 8, 1, 32)
    assert tag_a != tag_b


def test_different_salts_differ() -> None:
    tag_a = argon2id(b"password", b"saltsalt", 1, 8, 1, 32)
    tag_b = argon2id(b"password", b"saltsal2", 1, 8, 1, 32)
    assert tag_a != tag_b


def test_key_binds_output() -> None:
    tag_a = argon2id(b"password", b"saltsalt", 1, 8, 1, 32)
    tag_b = argon2id(b"password", b"saltsalt", 1, 8, 1, 32, key=b"secret!!")
    assert tag_a != tag_b


def test_associated_data_binds_output() -> None:
    tag_a = argon2id(b"password", b"saltsalt", 1, 8, 1, 32)
    tag_b = argon2id(
        b"password",
        b"saltsalt",
        1,
        8,
        1,
        32,
        associated_data=b"ad",
    )
    assert tag_a != tag_b


# --- Tag-length variability ------------------------------------------------


def _check_tag_length_variant(tag_length: int) -> None:
    tag = argon2id(b"password", b"saltsalt", 1, 8, 1, tag_length)
    assert len(tag) == tag_length


# --- Multi-lane / parameter edges ------------------------------------------


def test_multi_lane_parameters() -> None:
    # p=4, m=32: matches the RFC vector shape but with empty key/AD.
    tag = argon2id(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32)
    assert len(tag) == 32


def test_multiple_passes() -> None:
    tag_t1 = argon2id(b"password", b"saltsalt", 1, 8, 1, 32)
    tag_t2 = argon2id(b"password", b"saltsalt", 2, 8, 1, 32)
    tag_t3 = argon2id(b"password", b"saltsalt", 3, 8, 1, 32)
    assert len({tag_t1, tag_t2, tag_t3}) == 3


def build_suite() -> Suite:
    """Register every Argon2id unit test and parametrized tag-length case."""
    suite = Suite()
    for fn in (
        test_rfc_9106_vector,
        test_hex_form_matches_bytes_form,
        test_short_salt_rejected,
        test_tag_length_too_small_rejected,
        test_memory_below_minimum_rejected,
        test_zero_time_cost_rejected,
        test_zero_parallelism_rejected,
        test_unsupported_version_rejected,
        test_non_bytes_password_rejected,
        test_single_lane_minimum_memory_deterministic,
        test_different_passwords_differ,
        test_different_salts_differ,
        test_key_binds_output,
        test_associated_data_binds_output,
        test_multi_lane_parameters,
        test_multiple_passes,
    ):
        suite.add(fn.__name__, _wrap(fn))
    for tag_length in (4, 16, 32, 64, 65, 128):
        suite.add(
            f"test_tag_length_variants/{tag_length}",
            _wrap(partial(_check_tag_length_variant, tag_length)),
        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
