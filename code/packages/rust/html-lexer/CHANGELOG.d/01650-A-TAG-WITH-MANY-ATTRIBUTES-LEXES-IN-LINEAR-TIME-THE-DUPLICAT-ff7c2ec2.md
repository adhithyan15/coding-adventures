- A tag with many attributes lexes in linear time (the duplicate check in
  `state-machine-tokenizer` is a set lookup now). `tests/attribute_dedup_test.rs`
  pins first-duplicate-wins, the `duplicate-attribute` error, a clean slate
  per tag, and 30,000 attributes.

### Added
