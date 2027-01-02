## Unreleased

### Security
- The tables sized by the input are reserved with `try_reserve`; a refusal is
  an error (`OUT_OF_MEMORY_MESSAGE`).

- The nesting cap is 128 grammar rules, down from 170: a debug build needed
  more than 1 MiB of stack to reach the old one (CWE-674).

### Added
- `describe_parse_error`: a failure's reason and position without any of the
  stylesheet's text (CWE-209).
- One `cwe_<id>_` test per declared weakness class, allocator-backed tests, the
  BR10 lint sets and `#![forbid(unsafe_code)]`.
