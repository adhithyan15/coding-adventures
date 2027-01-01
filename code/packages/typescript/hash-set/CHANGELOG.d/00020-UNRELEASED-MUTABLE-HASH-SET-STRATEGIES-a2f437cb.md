## Unreleased - mutable hash set strategies

- Add `OpenAddressingHashSet<T>` and `SeparateChainingHashSet<T>` adapters over the mutable DT18 hash tables, retaining the existing immutable `HashSet<T>` export.
- Expose insertion-ordered snapshot iteration, deletion, clearing, and custom hash/equality callbacks, including `undefined` keys.
- Reject callback reentrancy through each backend's existing guard and cover bounded operation histories, edge keys, and downstream package builds.
