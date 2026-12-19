### Add the Rust Board VM TCP server and review profile

Adds `board-vm-tcp-server`, a bounded foreground TCP adapter that serves one peer at a time, keeps device custody through cleanup, and requires explicit cleanup retry. Adds named lifecycle coverage and a review-only BVM10 profile.

The local P100 batch (21 jobs) exercised 39 server cases, a 25-case repeat, 46 device cases, and two compiled mutation controls. Full-workspace CI remains pending. These scoped results make no formal CWE exclusion claim.
