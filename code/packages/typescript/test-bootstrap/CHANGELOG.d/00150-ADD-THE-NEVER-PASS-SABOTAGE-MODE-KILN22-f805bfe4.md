### Add the never-pass sabotage mode (KILN22 slice 1a, P19)

- Under `never-pass` every `expect` matcher (negated, `.resolves` and `.rejects` too), `expect.fail`, `expectCallOrder`, `assertProperty` and `Ctx.deepEqual`/`errorIs` fails. Normal mode is unchanged. Assertions in hooks and `describe` bodies keep their real verdict.
- Each test says whether its own body reached an assertion: `tf-never-pass: asserted "<name>"` or `tf-never-pass: no-assertion "<name>"`. `todo` and `skip` tests are never reported as asserted, and subtest or subtest-hook assertions do not count for the parent. TF01a §6.1 gives the grammar.
- Fixed: the CLI accepted `--sabotage` with test files and ran them unsabotaged, exit 0. `never-pass` now reaches them; other modes with files are a usage error (exit 2).
- New `src/sabotage.ts`, `tests/never-pass.test.ts` (with negative controls) and specimen suites under `tests/fixtures/never-pass/`.
