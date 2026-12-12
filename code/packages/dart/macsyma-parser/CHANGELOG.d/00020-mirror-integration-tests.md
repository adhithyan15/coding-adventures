## 0.1.1

- Test completeness: mirror the reference's 5 integration tests
  from `rust/macsyma-parser/tests/test_parser.rs` (missed in the
  initial port, whose recon only read `src/lib.rs`): statement
  counts, precedence-cascade presence, function definitions/calls,
  lists/comparisons/logic/dollar terminators, and control-flow
  grammar forms. No library changes.
