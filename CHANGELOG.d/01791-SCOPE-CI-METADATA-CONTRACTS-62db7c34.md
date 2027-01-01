### Scope CI metadata contracts and reconcile daily

- Standalone prose spec changes run the benchmark content guard on the
  changed documents and skip the full metadata job.
- Main's midnight UTC build reconciles the complete repository metadata
  inventory. Incremental changes that touch metadata inputs still run
  their required gate.
- The Python test-bootstrap build owns the bootstrap and fuzz corpus
  validators. Incremental benchmark content checks scan changed paths.
