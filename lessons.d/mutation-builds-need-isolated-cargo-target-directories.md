---
category: Testing & coverage
---

# Mutation builds need isolated Cargo target directories

When a source mutant and the clean checkout share `CARGO_TARGET_DIR`, Cargo can
reuse the mutant's executable for a later baseline test. A green baseline after
`cargo clean` proves the clean source still passes, but it cannot repair the
independence of the earlier mutation result.

Give every mutant its own source copy **and** a unique target directory, separate
from both the ordinary build target and the LLVM coverage target. Record the
mutated source hash, built executable hash, exact test command, and expected
failure; also hash the normal source and executable before and after. Never use
a cleanup-and-rerun as a substitute for isolated mutation evidence.
