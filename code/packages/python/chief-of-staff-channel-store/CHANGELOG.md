# Changelog

## Unreleased

- Port test suite off `pytest` onto `python/test-bootstrap` (`tests/test_d18p_fixtures.py`).

## 0.1.0

- Add exact D18P codecs, keys, durable transitions, and endpoint roles.
- Consume the shared Rust-generated D18P conformance manifest.
- Keep sealed-grant cryptography behind the explicit #141 provider boundary.
