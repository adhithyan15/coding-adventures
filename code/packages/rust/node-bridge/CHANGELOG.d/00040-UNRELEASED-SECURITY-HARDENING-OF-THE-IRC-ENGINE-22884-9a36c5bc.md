## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- JavaScript array lengths are capped at 2^20 before anything is allocated, the
  initial reservation at 4096, with fallible growth (CWE-770). A huge
  `new Array(n)` used to abort Node.
- String and Buffer copies use fallible allocation; a throwing element getter
  propagates its exception instead of panicking.
- **Breaking:** `vec_str_from_js` returns `Option<Vec<String>>` and throws when
  given a non-array or an over-long one. `vec_buf_from_js` throws on over-long
  arrays.
- New: `strict_vec_str_from_js`, `integer_in_range`, `MAX_JS_ARRAY_LEN`, the
  `bounded` module and its tests.
