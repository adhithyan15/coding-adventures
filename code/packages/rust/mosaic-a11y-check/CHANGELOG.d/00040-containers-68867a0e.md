### Containers: checks and the reader (UI97 brick 5)

- New findings: `EmptyContainer`, `EmptyGroupName`, `TooDeeplyNested`. A screen
  with an empty `group` node, which passed before, is now reported.
- A named group is now said as `Name, group` and, after its contents,
  `Name, end of group`. It was said as its name alone. The two utterances share
  the group's id.
