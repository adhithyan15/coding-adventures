# CI-S16: No code may change code it does not own at runtime

## Status

Phase 1 (detectors JS1-SH1, exact per-file count ratchet, CI wiring, frozen
TypeScript test-bootstrap) is implemented in `code/scripts/monkey_patch_policy.py`,
seeded from the tree it was written against, and wired into the "Repo-wide
metadata contracts" job. **Its repository-wide check is currently disabled
there** (#21974); only the script's unit tests run. Phases 2-4 are specified
here and **not
implemented**. The "Coverage and honest gaps" section lists what
the gate cannot see. A check that does not exist is not a passing check.

## Why

Monkey patching means reaching into a module, class, prototype, global or
built-in that some other code owns, and changing what it does while the
program runs. Every language in this repository can do it. In each one it
trades a design problem today for a failure that turns up somewhere else,
later, and in someone else's change.

1. **`Expectation.prototype.rejects` (#21865).** `fs-adapter`'s tests needed
   `expect(promise).rejects.toThrow(...)` before `test-bootstrap` offered it,
   so they assigned a method to `Expectation.prototype.rejects`. When
   test-bootstrap later shipped `rejects` as a getter, the assignment threw
   `Cannot set property rejects of #<Expectation> which has only a getter`,
   and every TypeScript package that imported `fs-adapter`'s test setup went
   red on main. The patch was correct when it was written. It broke because
   nobody who changed the owner could see that someone else had redefined it.
2. **Package globals flipped by tests.** A test that writes
   `local $Some::Module::FLAG = 1`, `module.FLAG = True` or
   `pkg.nowFunc = fakeNow` reaches past the module's interface into its
   state. Tests that run in parallel (`node:test` concurrency, `go test
   -parallel`, `cargo test` threads, `prove -j`) then race on that state,
   and the production code keeps a mutable switch that exists only so tests
   can flip it.
3. **Whole-module mocks.** `vi.mock`, `jest.mock`, `unittest.mock.patch`,
   `:meck`, `mockStatic` and `Test::MockModule` swap a module out for
   everyone in the process. The test then passes against a module that does
   not exist, and the coupling it was hiding (a library that reaches for
   the filesystem, the clock or the network on its own) stays hidden. That
   is exactly what [CLAUDE.md](../../CLAUDE.md) rules 16-19 and
   [Spec 13](13-capability-security.md) forbid: host services arrive as
   injected capabilities, and a seam that only exists through patching is a
   seam that capability analysis cannot see.
4. **Patching defeats capability security.** A dependency that can replace
   `globalThis.fetch`, `fs.readFileSync`, `Kernel#system`, `os.environ` or
   `CORE::GLOBAL::open` can widen its own authority and every other
   module's, silently. [VER00 §8](VER00-verified-shipping-program.md)
   assumes code cannot rewrite the capabilities it was handed. Monkey
   patching is the classic way that assumption fails.

## Rules

* **R1. Code changes only what it owns.** No library, program, script or
  test, in any language, may add, replace, wrap or remove a member of a
  module, class, prototype, object, function, namespace, global or built-in
  that it did not define. "Defined" means created in the same file (for a
  class, the file that declares it), or constructed by the code doing the
  change (a test may configure the fake it just built).
* **R2. Collaborators are injected, so tests never need to patch.** A unit
  that needs the clock, filesystem, environment, network, randomness,
  timers, a process or another component takes it as a constructor or
  function parameter typed by a narrow interface, as rule 16 of CLAUDE.md
  already requires. Tests pass a fake or a spy (`fn()` in test-bootstrap)
  through that parameter and assert on calls, including call order
  (`expectCallOrder`). The `Scheduler` timer pattern and the injected
  `CsvTableReader` are the models. When a unit has no seam, the fix is to
  add the seam, not to patch around it.
* **R3. A missing feature is added where it belongs.** If a test framework
  lacks a matcher, add it to that framework (test-bootstrap, minitest
  helpers, the Perl harness), or write a standalone helper such as
  `expectRejects(promise, matcher)`. Never add it to the framework's
  objects from outside.
* **R4. Configuration is a parameter, not a switch in module state.** A
  behaviour that tests need to select (a capture strategy, a timeout, a
  platform path) is an argument or an option with a production default.
  Tests do not assign to another package's variables, process environment
  (`os.environ`, `ENV[]`, `%ENV`, `os.Setenv`, `std::env::set_var`,
  `System.setProperty`, `Application.put_env`) or standard streams
  (`System.setOut`, `Console.SetOut`, `$stdout =`). They pass an
  environment map or a stream to the unit under test.
* **R5. Owners defend their objects where the language lets them.** Public
  objects that callers must not change are frozen or sealed:
  `Object.freeze` on exported singletons and class prototypes in
  TypeScript/JavaScript, `freeze` on Ruby modules and constant tables, a
  read-only metatable (`__newindex` that errors) on Lua module tables,
  `final`/`sealed` classes on the JVM and .NET, `final` classes and no
  `dynamic` members in Swift. A freeze is defense in depth: it turns a
  silent patch into an immediate, local error at the patch site, instead
  of a distant failure when the owner changes.
* **R6. Additive, scoped extension mechanisms are not patching.** Kotlin
  extension functions, C# extension methods, Swift extensions that only
  add members, Rust traits, Go methods on local types, Elixir behaviours
  with Mox-style explicit mocks, and Ruby refinements (lexically scoped)
  add names without changing what existing code sees. They are allowed.
  Reopening a class you do not own to change or add behaviour globally is
  not.
* **R7. A test runner may set up its own realm, once.** The one exception to
  R1, approved by the owner on 2026-12-25 for
  [BR05](BR05-react-testing-dom.md): a test runner may define the globals of
  the realm it creates, once, before any tested module loads, from a single
  named preload module in the runner's own package. Nothing else is excused:
  see [The runner-realm exception](#the-runner-realm-exception).

What is out of scope: toolchain instrumentation the test runner itself
applies (coverage counters, the Node test runner's module loader), and
code generators that emit a class's members into the class's own file.

## The runner-realm exception

**Why it exists.** React DOM decides at import time whether a DOM exists, and
Testing Library binds `document.body` at import time. A DOM passed in later is
silently wrong. The process that `node --test` starts for one test file is a
realm the runner created, so the runner may furnish it before anything else
runs, much as it chooses the program's entry point.

**The only exempted file** is
`code/packages/typescript/test-bootstrap/src/dom-preload.host.ts`
([BR05 §7](BR05-react-testing-dom.md#7-the-runner-option-test-bootstrap---dom)),
and only for one statement that defines a closed list of names with
non-writable, non-configurable descriptors.

**Still forbidden:**

| Who or what | Example | Stopped by |
|---|---|---|
| Tests | `window.matchMedia = fake` | `TypeError` at run time; JS2 where the CI-S16 check runs |
| Libraries, including `dom-env` | `globalThis.document = doc` | `TypeError` under `--dom`; JS2 where the CI-S16 check runs. `dom-env` returns values and never installs them |
| Any later redefinition, the preload's own included | a second `defineProperties` | the preload throws if a DOM exists; descriptors are non-configurable |
| A second exempted file | another preload in another package | `check-realm` rejects a second `runner-realm` entry. An unlisted preload elsewhere is only a JS2 finding, caught only by the full check, which is disabled until #21974 |
| Widening the one exempted file | a new global, a second statement | the pinned content hash, where `check-realm` runs |
| Loading the preload as a module | `import "@coding-adventures/test-bootstrap/dom"` | JS4 (below), where `check-realm` runs |
| Writing through an object | `window.navigator.clipboard = x` | the object is frozen ([BR05 §7.2](BR05-react-testing-dom.md#72-mechanism)); JS2 does not see it |

Writable objects such as `document`, and **new** global names (for example
through `Object.assign(window, ...)`), are not stopped by either.

### The script change (not made yet)

`code/scripts/monkey_patch_policy.py` does not implement this today, and the
preload does not exist. **Nothing enforces the static half today:**
`.github/workflows/ci.yml` has `monkey_patch_policy.py check` commented out
("TEMPORARILY DISABLED 2026-12-19", #21974), so JS2, a hash pin, a cap or a new
detector added to that command would run nowhere. The slice that adds the
preload (BR05 slice 8) therefore makes these changes first, each with a
negative-control test:

0. A `check-realm` mode covering the preload's hash and shape, `runner-realm`
   validation and its ratchet, and JS4. It runs as a blocking step in the
   "Repo-wide metadata contracts" job with `--base-ref origin/main`. It has no
   legacy backlog, so it does not wait for #21974. **The preload does not land
   until this step is blocking.** JS2 elsewhere stays unenforced until the full
   check returns.

1. Two constants: `REALM_PRELOAD_PATH` (the path above) and
   `REALM_PRELOAD_SHA256`, the SHA-256 of that file's bytes. Any edit to the
   preload then needs an edit to the gate, in view of the same review.
2. A category `runner-realm` in `CATEGORIES`. An entry in it is valid only if
   its key is exactly `<REALM_PRELOAD_PATH>::JS2` with count 1; that key is
   valid only in this category; its cap is 0 or 1.
3. For the pinned path, the scan fails unless the hash matches and the single
   JS2 finding's line is exactly
   `Object.defineProperties(globalThis, realmDescriptors);`. Any other finding
   in the file is unlisted and fails as usual. An unresolved check is not a
   pass.
4. `--base-ref`: a new key is still rejected, **except** this exact entry, and
   that exception applies only when the base has no `runner-realm` entry;
   otherwise the key must equal the base's key. A cap may rise only for `runner-realm`, from 0 to 1. A base allowlist with
   no `runner-realm` cap is read as cap 0; today's validator requires the
   exact category set, so without this the base fails to parse.
5. `seed` never assigns `runner-realm` to any other file.
6. A detector JS4 for any quoted or backtick string in a JavaScript or
   TypeScript file that ends in `test-bootstrap/dom` or contains
   `dom-preload.host`. This covers `export * from` and imports split over
   lines. The only exemption is the CLI's one line that builds the preload's
   URL, matched by exact path and line; tests of the preload go through the
   CLI's `--dom`. `validate_allowlist` rejects any `::JS4` key and `seed` fails
   on a JS4 finding. A computed or concatenated specifier stays unseen. A
   `node --import` in a BUILD file or `package.json` is not a JavaScript string
   and is not matched.
7. Tests: the exempted shape passes; each of these fails: the same statement
   at another path (a full-check test, run only once #21974 is resolved), a
   changed byte in the preload, a second statement, a second `runner-realm`
   entry, a cap of 2, a `runner-realm` entry for another key under
   `--base-ref`, a changed key when the base has one, a `::JS4` allowlist
   key, and a JS4 import written each way.
8. `.github/CODEOWNERS` names the preload and `monkey_patch_policy.py`
   (added with this spec), so that changing the exemption or its gate asks for
   the owner's review where the branch ruleset requires code-owner review.
   `.github/workflows/ci.yml`, which could drop the `check-realm` step, is not
   code-owned; code-owner review is effective only if the branch ruleset
   requires it, and neither point has been verified.
9. `.gitattributes` pins the preload to `eol=lf` (added with this spec), so the
   content hash is the same on every checkout.

The limits of the lexical scanner still apply to every other file.

## Sanctioned replacements

| Instead of | Do |
|---|---|
| `Expectation.prototype.x = ...`, `expect.extend`-style patches | Add the matcher to test-bootstrap, or write a standalone helper function |
| `vi.mock("./fs")`, `jest.mock`, `mock.patch("pkg.mod.fn")`, `:meck.new`, `Test::MockModule`, `mockStatic` | Inject the collaborator through a parameter typed by a narrow interface; pass `fn()` spies or a hand-written fake |
| `vi.useFakeTimers`, `Date.now = ...`, `time.time = ...` | Inject a `Clock`/`Scheduler`; the test advances its fake explicitly |
| `globalThis.fetch = ...`, `window.x = ...` | Inject a `Fetch`/host interface; the DOM goes behind a wrapper interface |
| Installing `jsdom` globals by hand for React tests | `test-bootstrap --dom` (R7) |
| `os.environ[...] = ...`, `local $ENV{X}`, `t.Setenv` | Pass an environment map to the unit; the application boundary reads the real environment once |
| `local $Pkg::FLAG = 1`, `module.FLAG = True`, `pkg.nowFn = fake` | Make it an option with a production default |
| Reopening `String`, `Array`, `Hash`, `Kernel` in Ruby | A module function, a refinement, or a value object |
| `*Other::sub = sub {...}`, `CORE::GLOBAL::` overrides in Perl | Pass a code reference in |
| `string.x = ...`, `_G` writes in Lua | A local module table |
| Method swizzling, `@_dynamicReplacement` in Swift | A protocol and an injected conforming type |
| `setAccessible(true)` to write private state, Harmony, PowerMock | A constructor parameter, a package-private seam, or an interface |
| `LD_PRELOAD`, `NODE_OPTIONS=--require`, `sitecustomize.py`, `PERL5OPT`, `RUBYOPT=-r` | An explicit dependency in the program's entry point |

## The gate

`code/scripts/monkey_patch_policy.py` scans every tracked file and counts
findings per file and detector. Most detectors are lexical, like CI-S15's.
Three are resolved, because a bare pattern there is either blind or noisy:
Python is parsed with `ast`, Go test files are checked against the package's
own top-level `var` names, and Perl and TypeScript compare a target against
what the file itself declares.

| Detector | Language | Shape |
|---|---|---|
| JS1 | TS/JS | A write to a prototype the file does not declare: `X.prototype.y =`, `Object.defineProperty(ies)(X.prototype, ...)`, `Object.setPrototypeOf(X.prototype, ...)`, `.__proto__ =`, where `X` is not a class or function declared in the same file. The `Expectation.prototype.rejects` incident. |
| JS2 | TS/JS | A write to a global, built-in or host object: `globalThis.x =`, `window.x =`, `global.x =`, `self.x =`; `Date.x =`, `Math.x =`, `JSON.x =`, `console.x =`, `performance.x =`, `Reflect.x =`, `Object.x =`, `Array.x =`, `String.x =`, `Number.x =`, `Promise.x =`; `process.x =` other than `process.exitCode`; `process.env.X =`, `process.env[...] =`, `delete process.env...`; `Object.defineProperty(globalThis|window|global|process|console|navigator|document|performance, ...)`. |
| JS3 | TS/JS | Whole-module and global mocking APIs: `vi.mock`, `vi.doMock`, `vi.unmock`, `vi.hoisted`, `vi.resetModules`, `vi.stubGlobal`, `vi.stubEnv`, `vi.spyOn`, `vi.useFakeTimers`, `vi.setSystemTime`; the same members on `jest`; `sinon.stub`/`sinon.replace*`; `node:test`'s `mock.method`, `mock.module`, `mock.timers`; writes to or deletes from `require.cache`; `Module._load`. Test-bootstrap's own `spyOn(` on an object the test did not construct is counted here too. |
| PY1 | Python | (`ast`) An assignment, augmented assignment or `del` whose target is an attribute (at any depth) of a name the module bound by `import` or `from ... import`, or `setattr`/`delattr` whose first argument is such a name. `mod.FLAG = 3`, `os.environ = {}`, `Path.read_text = fake`, `Layer.__call__ = patched`. A file that does not parse is a PY0 finding: an unresolved analysis is not a pass. |
| PY2 | Python | Patching APIs: `monkeypatch.<anything>`, `mock.patch`, `patch(`, `@patch`, `patch.object`, `patch.dict`, `patch.multiple`. |
| PY3 | Python | Process-wide state: `sys.modules[...] =`, `del sys.modules[...]`, `sys.modules |=`, `from sys import modules`, `sys.modules.pop/popitem/update/clear/setdefault/__setitem__/__delitem__` (the key of an assignment may hold one level of brackets); in test files only (a `tests/` or `test/` folder, `test_*.py`, `*_test.py` or `conftest.py`), `importlib.reload(`, `imp.reload(` and `from importlib import reload`, plus an `ast` pass that follows import names and layouts (`import sys as s`, `import importlib as il`, parenthesised imports, `operator.setitem`/`delitem(sys.modules, ...)`); `builtins.x =`, `__builtins__` writes; `os.environ[...] =`, `del os.environ[...]`, `os.environ.update/pop/clear/setdefault/popitem`, `os.putenv`, `os.unsetenv`; `sys.stdout/stderr/stdin/argv =`. `sys.path` setup is not a finding. |
| RB1 | Ruby | Reopening a core class or module at the top level of a file: `class String`, `class Integer`, `class Array`, `class Hash`, `class Object`, `class Symbol`, `class NilClass`, `class Float`, `class Numeric`, `class Proc`, `class IO`, `class File`, `class Time`, `module Kernel`, `module Enumerable`, `module Comparable`. A class of the same name nested in your own namespace is indented and is not reopened. |
| RB2 | Ruby | Runtime redefinition: `.stub(`, `Minitest::Mock`, `X.define_singleton_method`, `X.send(:define_method|:alias_method|:remove_method|:undef_method|:remove_const|:const_set|:include|:prepend)`, `X.class_eval`, `X.module_eval`, `X.class_exec`, `X.prepend`, `remove_const` on a constant receiver `X` (a capitalised name, possibly namespaced). |
| RB3 | Ruby | Process-wide state: `$stdout =`, `$stderr =`, `$stdin =`, `ENV[...] =`, `ENV.delete/update/replace/clear/store/merge!`. |
| PL1 | Perl | Glob replacement: `*Pkg::name =`, `local *Pkg::name =`, `*{"Pkg::name"} =`, `*{'Pkg::name'} =` where `Pkg` is not a package the file declares; any `CORE::GLOBAL::`; `no warnings 'redefine'` / `qw(redefine)`. |
| PL2 | Perl | Another package's variables and the environment: `$Pkg::v =`, `local $Pkg::v`, `local $Pkg::h{...}`, and the `@`/`%` forms, where `Pkg` is not declared in the file; `$ENV{...} =`, `local $ENV{...}`, `delete $ENV{...}`, `%ENV =`, `local %ENV`. |
| LU1 | Lua | Standard library and global mutation: `string.x =`, `table.x =`, `math.x =`, `os.x =`, `io.x =`, `utf8.x =`, `coroutine.x =`, `debug.x =`, `_G.x =`, `_G[...] =` (including multiple-assignment forms); `package.loaded[...] =`; `rawset(_G, ...)`; `setmetatable(_G, ...)`; `debug.setupvalue/upvaluejoin/setlocal/setmetatable`; `getmetatable("")`. `package.path`/`package.cpath` setup is not a finding. |
| GO1 | Go | `//go:linkname`; `bou.ke/monkey`, `gomonkey`, `monkey.Patch`. |
| GO2 | Go | In a `_test.go` file, an assignment to a top-level `var` declared in a non-test file of the same directory (`crossCheckParse = func(...)`, `GlobalRegistry = old`). Closure-local variables are not matched. |
| GO3 | Go | Process-wide state: `os.Setenv`, `os.Unsetenv`, `os.Clearenv`, `t.Setenv`, `os.Args/Stdin/Stdout/Stderr =`, `http.DefaultClient/DefaultTransport =`, `flag.CommandLine =`, `log.SetOutput(`, `time.Local =`. |
| RS1 | Rust | `std::env::set_var` / `remove_var`; `panic::set_hook` / `take_hook` outside generated code; `#[no_mangle]` or `#[export_name]` on a C library name (`malloc`, `free`, `calloc`, `realloc`, `memcpy`, `memset`, `open`, `read`, `write`, `exit`, `abort`, `getenv`, `time`). |
| JV1 | Java, Kotlin | `setAccessible(true)`; `System.setProperty/clearProperty/setOut/setErr/setIn/setSecurityManager`; `Locale.setDefault`; `TimeZone.setDefault`; `mockStatic`, `MockedStatic`, `mockkStatic`, `mockkObject`, `mockkConstructor`, `PowerMock`, `ByteBuddyAgent`. |
| CS1 | C#, F# | `Harmony`, `HarmonyPatch`, `MonoMod`, `Pose.`; `BindingFlags.NonPublic`; `Environment.SetEnvironmentVariable`; `Console.SetOut/SetError/SetIn`; `CultureInfo.CurrentCulture/CurrentUICulture/DefaultThreadCurrentCulture/DefaultThreadCurrentUICulture =`. |
| SW1 | Swift | `method_exchangeImplementations`, `class_replaceMethod`, `method_setImplementation`, `@_dynamicReplacement`, `dynamic func`, `dynamic var`, `setenv(`, `unsetenv(`. |
| DT1 | Dart | `HttpOverrides.global =`, `IOOverrides.global =`. |
| EX1 | Elixir, Erlang | `:meck`, `meck:`, `Mimic.`, `with_mock`; `System.put_env/delete_env`; `Application.put_env/delete_env`; `:code.purge/delete/load_binary`. |
| HS1 | Haskell, OCaml | `setEnv`, `unsetEnv`, `Unix.putenv`, `Obj.magic`. |
| CC1 | C, C++ | `RTLD_NEXT`, `__wrap_`, `--wrap=`, `#define` of a C library name (the RS1 list plus `printf`, `fprintf`, `puts`). |
| SH1 | Shell, workflows, BUILD, Makefiles, `package.json`, `mise.toml`, `.cmd`, `.ps1` | Code injected into another program at start-up: `LD_PRELOAD`, `DYLD_INSERT_LIBRARIES`, `NODE_OPTIONS` carrying `--require`/`--import`/`--loader`/`--experimental-loader`, `node ... --loader/--experimental-loader`, `PYTHONSTARTUP`, `sitecustomize`, `usercustomize`, `RUBYOPT` carrying `-r`, `PERL5OPT`, `-javaagent`. `PYTHONPATH` and `PERL5LIB` are search paths, not findings. An explicit `node --import ./file` or `--require ./file` on a command line is not a finding either: it is a visible entry-point dependency, and the file it loads is scanned by JS1-JS3. A loader is a finding because it can replace any module the program imports. |

| XX0 | Any covered file | A file a detector covers that could not be scanned: larger than 16 MiB, missing, a symlink or not a regular file. It goes through the ratchet like any finding, so an unscannable file fails unless it is listed. Python files over 2 MiB are scanned lexically but not parsed, and record PY0. |

**What is scanned.** Every tracked file whose name or extension a detector
covers, matched case-insensitively. There are no directory exclusions: a
tracked file under `build/`, `dist/`, `vendor/`, `target/` or a
`generated/` tree is code that ships or runs, so it is scanned, and
generated findings are listed like any other (the first review found that
excluding those segments let any PR hide a patch in a directory named
`build`). Only the gate's own script, its tests and its fixtures are
skipped, by exact path, since they must contain every shape. A NUL byte
does not make a covered file "binary": NULs are replaced and the file is
scanned, because most interpreters accept a NUL inside a comment. Paths
are decoded with `surrogateescape`, so a name that is not valid UTF-8 is
still read.

**Comments are scanned.** No line is skipped as a comment. Telling a comment
from code needs a tokenizer that understands every string form, and each
language here has one that can close on a line that looks like a comment: a
TypeScript template literal containing a line that starts with `/*`, Perl
`q{...}`, Ruby `%q(...)`, Lua `[[...]]`, Python triple quotes. The second
security review hid a patch behind exactly that. Scanning comments too
costs about 30 findings on today's tree (prose that quotes a banned shape,
such as a docstring explaining why `vi.mock` was removed), which the
allowlist records like any other. A false positive is safe; a skipped patch
is not.

**Cost.** A line longer than 4,000 characters is scanned as overlapping
4,000-character windows that advance by 2,000, so no character is skipped
and no match shorter than 2,000 characters is split. Every pattern is
bounded so that a line costs time linear in its length,
whatever it contains (repeats of members, items and bracketed spans are
capped). Repository names are never compiled into a pattern: GO2 tests
identifiers against a set.

**Key and allowlist.** Volume rules out CI-S15's per-statement keys: the
seed has well over a thousand Python patch sites alone. The key is
`<repo-relative path>::<detector>` and the value is an exact count. The
allowlist is `code/specs/data/monkey-patching/allowlist.json`: `schema`,
`category_caps`, and `entries` of `{key, count, category, reason,
reference}`.

* A finding in a file and detector that is not listed **fails**.
* A count above the listed count **fails** (a new patch in an old file).
* A count below the listed count also **fails**, with the edit to make:
  the change that removes a patch lowers the entry in the same commit, so
  the ratchet tightens and the removed patch cannot quietly come back.
  An entry whose count reaches 0 is deleted.
* Categories, each with a cap on the number of entries that may only go
  down:
  * `tracked-follow-up`: real patching, to be migrated to injection.
    `reference` is an issue or the literal `unfiled`.
  * `negative-control`: a test that attempts the patch to prove the owner
    refuses it (Perl test-bootstrap's sealed-sub tests, Lua test-bootstrap's
    hardened stdlib capture, TypeScript test-bootstrap's `frozen.test.ts`).
    The reason names the defence it proves.
  * `pattern-data`: the text matched is data, never executed as a patch:
    the capability analyzers' banned-API tables and evasion corpora, and
    Python 2 or tokenizer fixture files that do not parse as Python 3
    (PY0). Analyzer files are listed by exact path after a line-by-line
    audit, never by directory: the analyzers' own tests that really patch
    (`monkeypatch.setattr`, `t.Setenv`, `console.log =`) are
    `tracked-follow-up` like everyone else's.
  * `host-boundary`: the file is the capability backend that owns the host
    state it changes (the Go and Rust capability cages' environment
    backends). The reason names the capability.
* With `--base-ref REF`, the allowlist is compared with the one at `REF`:
  a new key, a higher count, a raised cap, or an entry moved out of
  `tracked-follow-up` into another category fails. Reviewers see growth as
  a change to the rule, never as a quiet edit to the list.
* Reasons are at least 20 characters.

The trade-off is stated, not hidden: a per-file count lets one patch be
swapped for another in a file that already has one at the same count.
Phase 3 replaces counts with per-statement keys file by file as files reach
zero-to-few entries.

**Seed.** 803 entries, 3,329 findings, scanning every covered tracked file
(about 51,000) in about 45 seconds:

| Detector | Entries / findings | Detector | Entries / findings |
|---|---|---|---|
| JS1 | 12 / 32 | GO1 | 1 / 2 |
| JS2 | 45 / 122 | GO2 | 44 / 225 |
| JS3 | 59 / 207 | GO3 | 33 / 160 |
| PY0 | 50 / 50 | RS1 | 164 / 290 |
| PY1 | 46 / 232 | JV1 | 1 / 1 |
| PY2 | 199 / 1,526 | CS1 | 8 / 33 |
| PY3 | 58 / 207 | SW1 | 1 / 1 |
| RB2 | 9 / 16 | EX1 | 5 / 28 |
| RB3 | 10 / 43 | HS1 | 2 / 8 |
| PL1 | 18 / 42 | CC1 | 1 / 4 |
| PL2 | 21 / 53 | SH1 | 4 / 6 |
| LU1 | 12 / 41 | RB1, DT1, XX0 | 0 |

By category: `tracked-follow-up` 737 entries (3,230 findings, all
`unfiled`), `pattern-data` 56 (62), `negative-control` 8 (35),
`host-boundary` 2 (2). Python carries most of the debt (PY2 alone is 1,526
patch calls in 199 files, 969 of them in `code/scripts/tests`). RS1
includes 58 generated `warrant_evidence.rs` copies that install a panic
hook; they are listed, not excluded, and are fixed once in the generator.

The incident's exact shape is still present and is now counted: tests that
`Object.defineProperty(Asn1Element.prototype, ...)` (`x509-extension`,
`der-asn1`) and `NativeEncoder.prototype` (`mermaid-diagram-image`), and
`music-machine-node`/`-web` source that assigns `PortableScore.prototype`
members from another module.

**Runtime defence (R5), in this phase.** test-bootstrap's TypeScript
`Expectation` class and prototype, `expect`, the asymmetric matcher
objects and prototypes, `vi` and `AssertionError` are frozen, with negative
tests showing that assigning `Expectation.prototype.rejects` or
`expect.foo` throws in strict mode. The other languages' test-bootstraps
follow in phase 2.

## Phases

| Phase | Deliverable | Status |
|---|---|---|
| 1 | This spec; rule 20 in CLAUDE.md; detectors JS1-SH1 with the exact count ratchet, base-ref growth check and negative-control tests; CI wiring in the "Repo-wide metadata contracts" job; TypeScript test-bootstrap frozen. | Implemented |
| 2 | Owners defend themselves in every language (R5): freeze test-bootstrap's public objects in Ruby (`freeze` on modules and classes), Python (read-only module attributes through a module subclass), Perl (sealed subs and `Internals::SvREADONLY` on exported variables), Lua (read-only metatables on module tables), and the other ports. A Ruby test helper freezes the core classes (`String`, `Array`, `Hash`, `Kernel`, ...) before the suite runs, so a reopen fails at the patch site. A Node pilot runs test-bootstrap's suite with `--frozen-intrinsics`. | Not implemented |
| 3 | Burn-down by language wave, each migrating patch sites to injected collaborators (R2) and options (R4), lowering counts in the same PR. Order: imported-prototype writes (JS1) and module-global flags (PY1, PL2, GO2) first, because they are the incident's shape; then whole-module mocks (JS3, PY2); then process-environment writes (needs an injected environment in each language). Files that fall to a few entries switch to per-statement keys. | Not implemented |
| 4 | Analysis beyond lexical patterns: the TypeScript compiler API for JS1/JS2 (aliases, computed members, `Reflect.set`), `go/ast` for GO2, and the capability analyzers (CA) reporting patch sites as undeclared authority. | Not implemented |

## Coverage and honest gaps

* The scanner is lexical outside Python. It sees the shapes above; it does
  not follow aliases (`const P = X.prototype; P.y = f`), computed member
  names (`obj[name] = f`), `Reflect.set`, `Object.assign(X.prototype, ...)`
  with a non-literal receiver, member chains longer than eight, Perl
  string-built glob names
  (`*{"${pkg}::$name"}`), Ruby `send` with a computed symbol, or Go writes
  through a pointer. Not seen is not clean.
* String literals are not stripped, so analyzer tables and fixtures that
  spell a banned shape are findings. They are allowlisted as
  `pattern-data` rather than hidden by a heuristic.
* Python's `ast` finds module attribute writes reliably, but not a patch
  made through an object obtained at runtime (`importlib.import_module(n)`
  then an assignment) or through `vars(mod)[...] =`.
* PY3 does not see the module table reached by a lookup
  (`getattr(sys, "modules")`, `sys.__dict__["modules"]`,
  `vars(sys)["modules"]`), through a variable (`table = sys.modules`), or
  through `__import__`. Its `ast` pass runs on test files only, and takes
  names from `import` statements without regard to scope.
* A per-file count cannot tell one patch from another (see above).
* Additive extensions (R6) are allowed by omission: there is no detector
  for Kotlin extension functions, C# extension methods or Swift
  extensions, because they cannot change existing behaviour.
* Toolchain instrumentation (coverage, the test runner's loader) is out of
  scope by R1's definition and is not scanned.
* A file over 16 MiB is an XX0 finding rather than a silent skip; none
  exist today. A single match wider than 2,000 characters could straddle
  two windows; no detector's shape is that wide once its repeats are
  bounded.
* PY1 and PY3 overlap on a few process-wide targets (`sys.stderr =`,
  `os.environ =`), so such a line counts under both. PY1 is not
  scope-aware: a local that shadows an imported name is counted.
* GO2 skips names a test file redeclares (`:=` or an indented `var`) and
  also counts `pkg.Exported =` from an external `_test` package; it does
  not see writes through pointers or `reflect`.
* RB1 and DT1 find nothing on today's tree; their tests prove they fire on
  the shape, so a first occurrence will fail the gate.
