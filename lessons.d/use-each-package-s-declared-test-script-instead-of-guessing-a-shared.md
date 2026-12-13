---
category: Testing & coverage
---

# Use each package's declared test script instead of guessing a shared runner path

The repository's TypeScript packages do not all use Vitest. Some package test
scripts compile a separate test tree and run Node's built-in test runner; others
invoke Vitest or another harness. Read the package's `package.json` scripts and
BUILD entry before selecting a test command. A guessed executable path can fail
before any test executes, and that is not test evidence.
