## Unreleased

- Security (CWE-770, CWE-400): `tree.text` and `control.outline` had no limit
  on what they returned, so nodes sharing one string could build hundreds of
  megabytes, or end in an untyped `RangeError`. New budget field
  `maxTextOutputBytes` (16 MiB) bounds each result; text node lengths are
  stored by `setText`, so the check is one addition a node. A separate field
  was chosen over reusing `maxTextBytes`, which bounds one stored node.
