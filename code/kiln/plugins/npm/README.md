# Kiln plugin: npm and TypeScript

Kiln's core knows nothing about any language (KILN22). This package is where the
npm and TypeScript knowledge lives: tool pins and probes, `UV_USE_IO_URING=0`,
`node_modules`, `npm ci --ignore-scripts`, the compiler, and how to decide that
a test run proved something. It is compiled into `kiln` and pure: it is given
bytes and returns values.

## Rules

| rule | kind | runs |
|---|---|---|
| `npm-ci` | fetch (network) | `npm ci --ignore-scripts --no-audit --no-fund` |
| `ts-build` | exec | `tsc -p tsconfig.json` |
| `ts-node-test` | exec | `tsc -p tsconfig.<action>.json`, then `node --test` |

The tool pins are Node 22.23.5 and npm 11.13.0, the pair CI installs (not the
npm that Node release bundles). npm is found from `node`'s own directory, so
the pinned version must be the copy there.

Actions named `install:<dep>` and `dep:<dep>` run in the sibling directory the
manifest names as `file:../<dep>`. A `dep:` action declares its dependency's
`tsconfig.json`, not its sources: the pack adds exactly the paths in `files`.

## The compiler's list

Every `tsconfig*.json` the declarations name, as an input or as a file of the
package, states `files` (unless another one only extends it), and neither it nor
anything it `extends` has `include`, `exclude` or `references`, whether or not
an action compiles with it. A package configuration lists only declared sources
and tests. The list equals
the TypeScript inputs of the actions that use it; every `source` file is read by
a build, every `test` file by a test action, and everything under `src/` is a
`source`. Otherwise planning fails with `compile-list-mismatch`.

## The test gate

A `ts-node-test` action passes only if all of this holds:

- every step exits 0;
- the report has no failure, skip, todo or cancellation, its summary counts
  agree, and the passing names (`suite > test`) are exactly the declared ones;
- every `src/**/*.ts` except `src/index.ts` has its own coverage record with at
  least 95% of lines and 95% of branches; an empty, duplicated or malformed
  report fails;
- every function in a source's record was called (`function-coverage`); a
  record without consistent `FN`, `FNDA`, `FNF` and `FNH` lines fails;
- `src/` holds only directories and regular `.ts` files;
- no source says `node:coverage`, `@ts-nocheck`, `@ts-ignore` or
  `@ts-expect-error`;
- `src/index.ts` holds only comments and `export ... from` statements;
- the `*.test.ts` files under `tests/` are exactly the declared ones, and none
  uses `.skip` or `.todo` or asks which mode it is in.

The 95/95 gate counts lines, branches and functions as Node reports them (every
function must be called). Those counts do not grow with the amount of code, so
the range judge below stands beside it.

`controls_test.go` plants each fault; `../../../programs/go/kiln/pilotcmd_test.go`
plants the main ones against the real runtime.

## The range judge

A large block that never runs, written on one line of a called function, is one
covered line and one branch. So a `ts-node-test` action must also pass the
range judge (KILN22 section 4.5), which only ever adds failures:

```text
NODE_V8_COVERAGE     the runtime's raw block ranges       v8ranges.go
  -> offsets in the compiled .js (UTF-16 code units)
  -> the compiler's .js.map                               sourcemap.go
  -> positions in the .ts source, and the verdict         rangejudge.go
```

A *position* is a distinct line and column of the source that the map names,
one for each piece of syntax, so layout, comments and types do not change the
count. "Covered" means **V8 reports it as executed**, which is not always that
it ran. For every source but `src/index.ts`:

- at least 95% of positions are covered (`range-coverage`), where unexecuted
  generated code with no mapping counts as positions that are not;
- every function was called (`range-uncalled-function`);
- it was loaded, and has code to measure (`range-not-measured`);
- the raw coverage, the compiled file and its map are there, consistent and
  within their limits (`range-unreadable`).

The compiled files and maps are captured after the compile and before the
tests, and may not change after (`built-file-changed`).
`rangejudge_test.go` holds the planted controls, over output of the real
compiler and runtime in `testdata/range/` (`generate.sh` there remakes it).

## What is shipped is what is measured

A file has the role `source` if and only if it is under `src/`; test `.ts`
files are under `tests/`. A compile or test run stages, from the package, only
sources, test sources and JSON, and no code from outside it. The barrel
re-exports only `./` paths, and no relative specifier in `src/` leads out of it
(a textual scan, which also reads comments and errs towards refusing;
`import(` and `require(` take one literal). The coverage records are of the
declared sources and nothing else.

## One text rule

Every file under `src/` and `tests/` and every compiler configuration is UTF-8
with no NUL, no byte-order mark, no U+2028 or U+2029, and no carriage return
except in CR LF (`source-text-encoding`). The compiler reads UTF-16, and ends a
line at U+2028, U+2029 and a lone CR; the coverage reader splits only at LF. A
file they read differently can hide code from the gate. Those three are the
only difference: the compiler's line breaks are LF, CR, U+2028 and U+2029, and
U+000B, U+000C and U+0085 are not among them.

A specifier in `src/`, after `from`, `import`, `import(` or `require(`, is a
relative path, a `node:` builtin (not `node:module`), or a path inside a
package the manifest lists in `dependencies` or `devDependencies` (under a
valid package name other than `module`), or exactly the package's own name.
The manifest has no `exports` or `imports`. `data:`, `#`, absolute and other
names are refused, as are `createRequire`, `getBuiltinModule`,
`/// <reference path=`, and a `\u` escape that writes an ASCII letter, digit,
`_` or `$`, in a string or out of one.

## Source maps

The runtime credits coverage through a script's source map, so only the
compiler may write one. Every configuration a test action compiles with has
`sourceMap: true`, itself or by what it extends (the nearest setting wins), and
no file under `src/` or `tests/` contains `sourceMappingURL` or `sourceURL`
anywhere (`source-map-comment`). The range judge reads the compiled output and
its map: the map is version 3, of exactly the one source, and the output ends by
naming it.

## Configurations and manifests

One strict reader (`strict.go`) reads them all: keys are exact, a repeated key
or a known key in another case is refused.

A manifest may have only these fields (`manifestKeys`): the descriptive ones,
`scripts`, `bin`, `files`, `exports`, `imports`, and `dependencies`,
`devDependencies`, `optionalDependencies`, `peerDependencies` and `overrides`.
Any other, `acceptDependencies`, `workspaces`, `bundleDependencies` and
`peerDependenciesMeta` among them, is refused. Every dependency name and
override key is a lower-case ASCII package name, since the package manager
folds case. `dependencies` and `devDependencies` may not take one name from two
places, and no other field may give a `file:` dependency a different spec.

Every other spec, in all four fields and in `overrides`, is a version or a range
of versions (`versionRange`). URLs, git addresses, `npm:` aliases,
`workspace:`, `link:`, local paths and archives, dist-tags and the empty spec
are refused: `npm ci` follows such a spec instead of the lockfile when the
version it finds matches. The lockfile's own entries are held to the same rule,
since it follows their specs too.

A `tsconfig` may hold only the keys
`$schema`, `extends`, `files`, `include`, `exclude`, `references` and
`compilerOptions` (the three lists empty), and is `strict` itself or by what it
extends. The compiler options taken:

- any value: `target`, `module`, `moduleResolution`, `lib`, `types`, `outDir`,
  `rootDir`, `declaration`, `declarationMap`, `sourceMap`, `removeComments`,
  `noEmitOnError`, `esModuleInterop`, `allowSyntheticDefaultImports`,
  `isolatedModules`, `verbatimModuleSyntax`, `resolveJsonModule`,
  `forceConsistentCasingInFileNames`, `skipLibCheck`;
- only `true`: `strict`, `noImplicitAny`, `noImplicitThis`,
  `strictNullChecks`, `strictFunctionTypes`, `strictBindCallApply`,
  `strictPropertyInitialization`, `alwaysStrict`,
  `useUnknownInCatchVariables`, `noUncheckedIndexedAccess`,
  `exactOptionalPropertyTypes`, `noImplicitReturns`, `noImplicitOverride`,
  `noUnusedLocals`, `noUnusedParameters`, `noFallthroughCasesInSwitch`.

Everything else is refused, `noCheck`, `allowJs`, `paths`, `baseUrl`,
`rootDirs` and `typeRoots` among it. `outDir` is a plain directory of its own.

## The install

It reads exactly the manifest, the lockfile and the sibling manifests; the
package may have no `.npmrc` or `npm-shrinkwrap.json`. The lockfile is version
3, every package in it has one `sha512-` integrity and the registry's own
address for its name and version
(`https://registry.npmjs.org/<name>/-/<base>-<version>.tgz`; aliases are
refused).

The lockfile is what the install does, so it is checked for the outcome, not
only the manifest. Each `file:` dependency of the manifest beside it is
`node_modules/<name>`, exactly `{"resolved": "<its directory>", "link": true}`.
Any other entry installed under that name, at any depth and in any letter case,
is refused, and so is any other link. A sibling's lockfile is held to its own
`file:` dependencies and may not give the built package's names to anything
else. A sibling's own entry (`../<dir>`) may hold no address, other name or
link, and no installed name part ends in `.` or `~`.

## Never-pass

`judgeNeverPass` (in `neverpass.go`) holds the rules for the sabotage run. No
rule runs it yet: the test library's preload is not on the main branch.

## What it does not catch

- A test with no assertion passes by name until the never-pass run exists.
- A test can print an asserted marker itself, detect the sabotage mode from
  error messages, or assert something trivial.
- Code started by a test could overwrite the coverage file after the runner
  writes it, or forge a raw coverage file. The range judge only adds failures,
  so that brings the verdict no lower than the line and branch floors give.
- V8 has no counter for some skipped code, so it reads as covered: the rest of
  a block after anything that throws, the unneeded right side of `??=`, `||=`
  and `&&=`, an unused default of a parameter or destructuring, arguments after
  one that throws, the update of a loop that always leaves from its body or
  never runs it, and the condition of a `do`-`while` that the body always
  leaves.
  The amount is **not bounded** by the 95% threshold. The tracer slice is the
  place to close it; the `gaps` fixture pins it. The fixtures change only when
  `testdata/range/generate.sh` is run; a test fails if they were not made by
  the pinned Node, so run it whenever the pin moves.
- Under 5% of a file may stay unexecuted, and added covered code raises the
  share. A long literal is one position.
- The checks on sources are textual. A directive or loader name assembled at
  run time (for instance a `sourceURL` inside a string given to `eval`) is not
  seen: coverage is reported by the process under test.
- A pull request can edit the declared names and the checks' inputs; judging
  from the base branch has to cover that.

## Port names

`Reader`, `Lister` and `TestRunResult` are hand-written mirrors of the planned
VER38 Warrant host contracts `host-text-read`, `host-entry-list` and the result
of `host-test-run`, to be replaced by generated interfaces.

## Several test actions, and Warrant names

A package may split its tests over several `ts-node-test` actions (unit,
property, fuzz, bounds). Each is judged on its own coverage. A `*.test.ts` file
on disk that no action runs is still `test-file-undeclared`.

An action that declares a `.warrant` file is held to it (`warrant-names`):
`unit` has one test `warrant example <name>` per `example` block, `property`
one `warrant claim <name>` per `claim`, and no others, except a test whose
declared name the owner file retires (`Action.RetiredTests`), so that a block is
removed first and its test second (KILN22 section 5.1).

It fails closed. A block opening must be indented, `example name:` or
`claim name:`, with nothing but a `--` comment after the colon; any other line that starts with
either word, in any case, fails, as does a block or test name used twice.
Before any `--`, a line that is not a comment may hold only printable ASCII,
spaces and tabs, so a header cannot be disguised. A file reports at most 50
failures and then how many more. Only an action that
declares the file may have a `warrant ...` test, and once the package has one,
`unit` and `property` must declare it. The check compares
names only; it cannot tell whether a test's body says what its block says.

`CoversContract` answers the pilot gate's narrower question for one copy of a
contract: does every block have its declared test? The gate asks it of base's
copy and of the head's (KILN22 section 5.1).

## Evidence minimums

A test states what it achieved by printing
`kiln-evidence <kind> <value> <full test name>`, and `Judge` holds it to a floor
(KILN22 slice 4b):

| action | who prints | floors |
|---|---|---|
| `property` | every declared test | `cases` >= 1,000 |
| `fuzz` | each declared test whose own name starts `fuzz target ` | `iterations` >= 20,000, `accepted` >= 1,000, and `code` records |

The floors are constants here; `Action.Floors` may raise one. The codes a
package's fuzz targets must reach are those of the `error` declarations in its
Warrant file, no more and no fewer. Failures: `evidence-record`,
`evidence-missing`, `evidence-below-floor`, `evidence-code-missing`,
`evidence-code-unknown`. `ContractErrors` lists a contract's codes for the gate,
and `EvidenceRemoved` says when a change drops the `property` or `fuzz` action
a property test or a fuzz target. It also names each base `property` test found
in another action, and each base fuzz target found in another action (with or
without the `fuzz target ` prefix) or left in `fuzz` without it, even when the
counts are unchanged. Names are compared exactly. The records are printed by head's test code, so the floors are
advisory, not a trust boundary, until base-built `pbt` and `fuzz` engines emit
them (tracked follow-up "engine-emitted evidence records", KILN22 section 11).
