## Unreleased — checked native cell access

- Store an opaque allocation class with each flat object and return exact live allocation metadata. Compaction preserves the class independently of the tracing layout.
