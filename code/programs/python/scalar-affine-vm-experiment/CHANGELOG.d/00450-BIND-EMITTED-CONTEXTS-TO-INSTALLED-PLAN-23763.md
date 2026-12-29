# Bind emitted command contexts to the admitted plan context

Each provider context emitted for train/resume now matches the admitted
full-run context after changing only its intended run ID. The controller checks
the existing 4096-byte bound, requires the expected initial and command run IDs
and selected revision, and uses type-sensitive compact JSON equality for the
parsed documents. It preserves every accepted provider string unchanged in
argv and routes refusal through the existing owned-case cleanup.
