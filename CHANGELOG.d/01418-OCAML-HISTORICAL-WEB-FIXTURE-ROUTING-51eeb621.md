### OCaml historical-web fixture routing

- Registered `ocaml/historical-web` as an exact consumer of the shared HWEB-00
  vectors for selection and fallback hashing.
- Verified Unix and Windows Kiln projections, the prerequisite edge to
  `ocaml/test-bootstrap`, and exclusion of neighboring vectors and the
  test-bootstrap package from HWEB-00 ownership.
