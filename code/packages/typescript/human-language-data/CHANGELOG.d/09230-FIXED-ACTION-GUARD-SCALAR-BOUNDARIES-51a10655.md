### Fixed: action guard scalar boundaries

A multiline step name could hide its sibling `uses` entry from the offline
action checker. Scalar indentation now starts at the mapping key after any
sequence dash and spacing, so actual sibling actions are counted and checked.
Legal folded/chomped/explicit-indent headers remain supported; malformed
headers are refused. Literal `uses:` text inside a scalar remains data.

Validation: the original bypass fails against the live workflow plus an added
unreviewed action; 14 guard tests pass, covering dash spacing, indentless
sequences, scalar-header variants and an approved sibling counted separately
from literal name text. Ruff and 90% combined statement/branch coverage pass.
