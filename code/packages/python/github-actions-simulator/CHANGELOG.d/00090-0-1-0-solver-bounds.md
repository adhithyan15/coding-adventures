### Security

- `CdclSolver` limits decisions and propagation steps as well as conflicts.
  Running out is `unresolved`, never `proved`.
- A workflow with more than 128 upload, download and publish steps is
  unresolved, and the race check walks each job's ancestors once.
