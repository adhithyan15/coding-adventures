## 0.5.1 - VER04y slice 8: a `profile machine` document is refused (test only)

- `tests/test_profile_header.py` feeds the shared `profile machine` lane-refusal fixture
  (`code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant`) to `parse_source`
  and pins the refusal this reader already gives: a `parse` error, "line 5: the only profile
  is `algorithm`". No source change, no wording change; aligning the sentence with the Rust
  W0809 text is the separate issue #21391.
