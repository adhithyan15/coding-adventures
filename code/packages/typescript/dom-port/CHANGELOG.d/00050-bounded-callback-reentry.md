## Unreleased

- Security (CWE-674): an `attributeChanged` that set its attribute again, or a
  `connected` that appended, recursed until the engine threw `RangeError`,
  possibly half way through a change. Lifecycle callbacks now share
  `maxDispatchDepth` with event dispatch, and an operation that would go past
  it is refused with `DomBudgetError` before it changes anything. The bound is
  on depth, not on the total number of calls.
