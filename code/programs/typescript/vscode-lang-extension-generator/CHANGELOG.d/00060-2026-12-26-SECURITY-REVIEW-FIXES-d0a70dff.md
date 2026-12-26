## 2026-12-26 - security review fixes

- A spec could name the sample `examples/sample.test.ts` and start it with a
  comment marker that was code, which `npm test` in the generated extension
  then ran (CWE-94). Three independent fixes:
  - the generated `test` script is `vitest run --dir tests --passWithNoTests`;
  - **Changed:** a file extension is `.segment`s of letters and digits, none of
    them `test` or `spec`. `.c++`, `.a-b` and `._x` are now refused;
  - **Changed:** a comment marker is 1 to 8 punctuation characters (not
    `[ ] ( ) + ' " \` or backtick), or `REM`.
- `--ext-version` must be a semantic version.
- The generated `serverPath` and `adapterPath` settings have
  `"scope": "machine"`, so a workspace cannot choose the binary (CWE-426).
- A language id is capped at 64 characters, an extension at 16 and the number
  of extensions at 32. All three are injectable limits.
- Spec values in messages are quoted as JSON strings, and every error is one
  line with control characters escaped (CWE-117, CWE-150).
- A `*/` in a binary name can no longer end a doc comment in the generated
  TypeScript, even if validation were bypassed.
- The Node adapters moved from `src/index.ts` to `src/node-host.ts`, so tests
  can use the real ones.
