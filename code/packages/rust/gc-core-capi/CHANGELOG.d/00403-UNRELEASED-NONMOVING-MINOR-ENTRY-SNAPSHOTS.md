## Unreleased — incoming roots for non-moving minor entries

- Consume Linux x86-64's initialized pre-prologue RBX, saved caller RBP and
  R12–R15 snapshot in both direct minor-precise exports and their non-moving
  minor safepoint branch. Reuse the validated caller/global root construction
  and retain the attestation-first gate, plain collector and non-Linux body.
- Pair live R12 membership-before-payload-read with dead-young reclamation on
  four native routes under the real policy. Cover snapshot/caller/global roots
  and cold reclamation with actual non-moving minor collector inputs, plus
  unattested no-op controls. Keep the original Twig 13-byte assertion intact.
- Specify the object-count policy training before implementation and document
  why payload-size differences do not determine this fragmentation signal.
  Incremental, non-Linux, FP, complete coverage and qualification remain outside
  this finite extension.

