## Unreleased — Select Unicode 17 jobs by checked inputs

- Select the six Unicode 17 conformance jobs from the generated tables,
  Unicode license copies and shared generator inputs they actually check.
  Lua setup still selects only the Lua job. A Graph change retains its genuine
  Haskell build-tool BUILD dependency without launching unrelated Unicode
  checks. Replayable Go controls cover all generated outputs, the emitted
  graph-only plan, direct and shared inputs, and fail-open selectors.
