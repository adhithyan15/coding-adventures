## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- `affectedNodes` now throws for a non-array or an array over 2^20 elements
  (follows the `node-bridge` change to `vec_str_from_js`).
