### Inject the sabotage mode by preload

- The mode is chosen with `node --import @coding-adventures/test-bootstrap/never-pass --test ...` (new `src/never-pass.ts`), once per process. The library reads no environment variable and declares no capability. The `./sabotage` subpath is closed.
