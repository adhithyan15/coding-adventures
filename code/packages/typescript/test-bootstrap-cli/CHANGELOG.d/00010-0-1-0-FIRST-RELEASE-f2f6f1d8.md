## [0.1.0] - First release: the command line moves here from test-bootstrap

New composition package (VER38 9.4, KILN22 P24), built on
`typescript/cli-builder`, with in-package mirrors of the host ports (P27).

Changes from the command as it was in `test-bootstrap`:

- Test files get an empty environment (P26). `TF_SEED`, which nothing read, is
  no longer set.
- A run that cannot start, or is ended by a signal, now fails. A spawn that
  failed used to exit 0.
- A run is limited to 10 minutes and 16 MiB of output.
- A test file must be a `.js` or `.ts` family file whose path holds no
  `* ? [ {`. `TF_CORPUS` must name a `.tfv` file.
- A self-corpus with no cases fails.
- Diagnostics are one escaped line each, prefixed `problem: ` or `info: `;
  usage error codes are CLI Builder's.
- The exit status is assigned, not forced with `process.exit`, so piped output
  is not cut.
