- Bound decoded output queues by bytes as well as item count, discard buffered
  values on failure, and enforce lifetime plugin-log byte and entry budgets.
