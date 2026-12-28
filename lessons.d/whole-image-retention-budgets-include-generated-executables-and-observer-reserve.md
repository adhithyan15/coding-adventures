---
category: Testing & coverage
---

# Whole-image retention budgets include generated executables and observer reserve

A fixture emitter compiled and returned successfully, but its observer could not finish retaining every whole ELF file within the declared evidence allowance. Ten generated executables were larger than estimated, and the allowance also reserved space for observer metadata. The compiler result and failed retention gate were distinct facts.

Budget every generated executable and object as well as the host emitter, whole-content duplicates, allocated-block rounding, and metadata reserve. After a completed build, a separately reviewed current/quiescent inventory can bound any missing whole-file copies exactly. Preserve the failed receipt; supplemental retention does not rewrite it or make the interrupted target eligible for compiler-cache reuse. Retain and verify the selected originals and copies before interpreting native observations, and use a fresh target for later compilation when the prior postgate is inadmissible.
