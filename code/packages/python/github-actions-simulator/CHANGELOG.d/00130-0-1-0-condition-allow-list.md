### Security

- Proofs no longer rest on the expression evaluator. An `if:` must be one of a
  short list of exact texts. Before, a main-only guard written as a block
  scalar, or `!github.ref != 'refs/heads/main'`, was proved main-only although
  GitHub runs it from any branch.
- The evaluator binds `!` tighter than `==`, and no longer trims around
  `${{ }}`.
- Publishing jobs and the jobs they wait for must run on a literal `ubuntu-*`
  label.
- Concurrency groups must be plain names and are compared without regard to
  case.
