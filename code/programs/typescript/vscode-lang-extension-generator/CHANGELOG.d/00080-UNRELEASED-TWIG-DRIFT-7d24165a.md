## Unreleased — the tracked twig-vscode copy is checked (#24165)

- A debugger extension now declares `contributes.breakpoints`, so gutter
  breakpoints work in the released `.vsix`.
- With both a language server and a debugger, activation no longer waits for
  the server, so a missing server binary cannot block debugging.
- The generated `tsconfig.json` excludes `*.test.ts` and `*.spec.ts`.
- New `tests/twig-vscode-drift.test.ts` fails when the tracked `twig-vscode`
  copy differs from the generator's output.
