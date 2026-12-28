## [Unreleased]

- The rest of the build tool's package-controlled log text can no longer issue
  GitHub Actions workflow commands (#22687): progress-bar names, the Starlark
  warning, discovery, resolver, plan, hash and Kiln export errors, the Git diff
  failure line and the executor's prune warning print CR, LF, `::` and `##[`
  visibly escaped. Validator errors and git's standard error keep their line
  breaks inside a stop-commands block.
- A Starlark runtime error no longer crashes with Go's raw panic text. It is
  reported escaped, and the run still exits 2.
- Problem matchers still scan these lines. Removing them is deferred (see the
  README).
