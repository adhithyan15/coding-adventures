# Superseded source preparation, never built

This binds source extraction and a reviewed builder for candidate17334. The
full VM run then exposed a grossly conservative subtree-depth price on the
deep-stack fixture. The proposed probe-depth correction supersedes that source.
No library or benchmark was compiled by this builder, no benchmark executable
ran, and no timing exists for this pair. The required build-gate file remains
absent. The independently reviewed fixture/harness are unchanged; a fresh source
pair and qualification are required for the corrected implementation.

The old preparation is retained as history, not release or speed evidence. The
script is inert text, not invoked by any package or repository build. Original
source files remain bound by Git identities and the extracted-file hashes in
prepared.json; no native binaries are included here.
