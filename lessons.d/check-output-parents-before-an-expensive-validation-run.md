---
category: Testing & coverage
---

# Check output parents before an expensive validation run

A fixed validation command completed its expensive execution path but could not
publish a receipt because its caller-owned output directory did not exist. The
capture correctly retained a nonzero exit; completed inner fragments were not
treated as a published or verified receipt.

Prepare the private output parent and verify its type, mode, ownership and
no-overwrite state before launching the command. Keep that precondition in the
launcher so a new evidence directory cannot silently omit it. Preserve failed
attempts and rerun the actual command after correcting caller setup.
