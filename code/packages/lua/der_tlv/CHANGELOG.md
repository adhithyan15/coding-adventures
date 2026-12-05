# Changelog

## 0.1.1 - 2026-12-01

- Ported test suite from `busted` + `dkjson` to `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `StrictJson`, TAP v14 output) while preserving all 54 `der-tlv-v1` conformance cases, `luacheck --std lua54`, and `luacov` 95%+ coverage verification.

## 0.1.0 - 2026-09-20

- Add the portable, bounded DER TLV decoder and cursor.
- Consume all 54 language-neutral conformance cases.
- Add syntax, LuaCheck, and 95% line-coverage gates on Unix and Windows.
