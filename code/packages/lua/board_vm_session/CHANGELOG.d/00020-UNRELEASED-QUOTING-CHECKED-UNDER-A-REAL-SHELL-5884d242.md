## Unreleased — quoting checked under a real shell

- New test, "runs no part of an argument as shell code". It runs the command line `posix.command_line` generates (a hostile argument with quotes, `;`, `$(...)`, backticks, a newline and a trailing backslash) under a real `sh`, with stdin from `/dev/null`. It then checks that no injected `touch` ran.
- This is the test that catches a broken quoter. The session-level test could not: a quoter that leaves a quote open makes the shell wait for more input while it holds the response FIFO, and the client, with no read timeout in standard Lua, waits with it, so that test hung instead of failing.
- Negative controls, applied by hand: a quoter that does not escape `'` and one that uses double quotes each fail the new test, in under 30 ms.
- The test removes its marker before asserting, so a failing run leaves nothing in the temporary directory.
