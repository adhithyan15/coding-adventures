---
category: Security boundaries
---

# Block scalar bodies begin relative to the mapping key after a YAML dash

The action guard used the sequence dash's indentation as the boundary of
`- name: |`. A valid sibling `uses` is indented farther than that dash, so an
extra unreviewed action was skipped as scalar text while the existing action
counts still matched. Use the actual key column, including the dash's spacing.
Test multiline names as well as shell bodies, indentless sequences, different
dash spacing, folded/chomped/explicit-indent headers and a known approved
sibling that must be counted. Keep literal `uses:` text inside the name as
data. The regression was reproduced against the live workflow plus an extra
step before fixing the checker.
