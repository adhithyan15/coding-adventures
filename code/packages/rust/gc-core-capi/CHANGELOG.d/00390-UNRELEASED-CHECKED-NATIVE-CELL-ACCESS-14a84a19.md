## Unreleased — checked native cell access

- Validate cell class and complete field bounds under the heap lock. Preserve all 64 result bits and run the write barrier for successful stores. Register the pair tracing layout per heap.
