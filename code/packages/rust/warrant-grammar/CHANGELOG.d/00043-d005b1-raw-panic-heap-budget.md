# Superseded proposal: increase the B1 raw panic budget

An earlier proposal raised the `raw` heap bound in the D005b1 tuple fixture
from 128 to 192 bytes after macOS ARM64 CI measured 144 bytes in the filtered
panic scenario. That measurement does not include conversion into
`Err(PANIC)`: the observed `raw` call unwinds out of `obs_scope` before
`contained` constructs the Warrant error value. D212 (`00044`) supersedes this
proposal with a fixture-only panic-hook parity control while retaining the
original 128-byte bound. The Linux control confirms deliberate hook allocations
are counted; a native macOS rerun is still needed to determine whether the
default panic hook explains the reported excess.
