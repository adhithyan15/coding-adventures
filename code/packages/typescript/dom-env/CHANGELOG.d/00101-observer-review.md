### Security

- A failing scheduler is reported after the change is whole, so a reporter can
  no longer leave a tree inconsistent (CWE-367).
- Every committed attribute change is recorded, though a meter throws (CWE-755).
- Mutation records are charged for the whole of a removed subtree;
  `maxMutationOldValueBytes` became `maxMutationRecordBytes` (CWE-770).

### Changed

- A delivery chain past its limit drops only the records of observers that fed
  it.
- `resetDocument` forgets observations, records and pending frames, and is not
  stopped part way by a budget.
- `maxMutationObservers` counts one tree.
