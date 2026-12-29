Invalidate suspended probe ring iterators after mutation
Iterators capture the current window when first advanced. A successful append
or reset refuses further reads from a suspended iterator with pending entries.
Rejected mutations preserve iteration, and wire bytes and capacity are unchanged.
