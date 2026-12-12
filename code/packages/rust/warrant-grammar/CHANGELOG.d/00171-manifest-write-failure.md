# Propagate evidence manifest write failures

Generated harnesses now exit with status 1 when a requested evidence manifest
cannot be written, after emitting and flushing the complete TAP report.

Mixed B1/B2 suites also propagate write errors while preserving the publication
guards and the single-use suite ticket.
