The OCaml capability-gate workflow contract now checks that `ci-gate` still
depends on `detect`, `contracts`, and `ocaml-capability-gate` by job-scoped
membership. Adding or reordering another required job no longer creates a
false failure, while omitting the OCaml gate remains rejected.
