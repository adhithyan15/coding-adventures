# The CLI Builder contract (`cli-builder.warrant`)

[`cli-builder.warrant`](cli-builder.warrant) states what CLI Builder's public API **should** do, in
any language. It builds on [cli-builder-spec.md](../../cli-builder-spec.md) and
[cli-builder-v1.1-spec.md](../../cli-builder-v1.1-spec.md). The reference implementation is
[`typescript/cli-builder`](../../../packages/typescript/cli-builder/), which **does not conform
today**: the table below lists where. No package source was changed to write this.

## What it covers

| Port (VER37 §3) | Operation | Takes | Gives |
|---|---|---|---|
| SpecLoader | `load` | the spec **text** | an opaque `LoadedSpec`, or one `SpecError` |
| ArgumentParser | `parse` | `LoadedSpec`, the arguments after the program name, the injected `pathKind` | `Outcome`: values, help, version or diagnostics |
| HelpRenderer | `help` | `LoadedSpec`, a command path | help text |

It also covers spec validation, the reading of each argument, positional resolution, flag
constraints, typed errors, limits and a CWE map. Token classification, positional resolution and
flag validation appear only as reference models: they are not public operations.

**No host access.** No operation takes a path to read, reads the process's argv, looks at the file
system, prints or exits (CLAUDE.md rules 16–19; owner decision P22, host services as Warrant
contracts). The composer reads the spec file, strips the program name, injects `pathKind` and prints. A
factory port creates the three ports. The language on `main` has no `port` or factory declaration,
so this split is prose.

**`pathKind` (owner decision P28, VER38 Q7: "Inject a pathKind function").** The composer injects
`pathKind(path) -> file | dir | missing`. It is called once per non-empty `file` or `directory`
value taken from the arguments, and for nothing else. Without it such a value is refused with
`CliError.PATH_CHECK_UNAVAILABLE`; `missing` gives `PATH_NOT_FOUND` and the other kind
`PATH_WRONG_KIND`. It is a plain function, not a Warrant host port. Warrant has no function types,
so the `.warrant` models it as an optional table of answers (`Option<List<PathEntry>>`); a lane
takes a function, on `parse` or when the parser is created. Because this package is in
test-bootstrap-cli's closure it depends on no `*-contracts` package (P27).

## Divergences: current TypeScript against the contract

Lines are in `code/packages/typescript/cli-builder/src/` at `dd583163548`. "Observed" rows were
run against the package; "read" rows come from reading the source. Rows marked **Fixed** keep the
old behaviour and line numbers as a record; their regression tests are in
`code/programs/typescript/cli-builder-test-cli/tests/wrong-results.test.ts`. The other rows are
still open.

The resource and leak rows (S1 to S6, L13) were closed by the second #22609 change; their
tests are in `tests/hardening.test.ts` of the same program.

What the fixes do not yet match:

- A bad spec is still a `SpecError` with prose (L11). Only the size and text refusals carry a
  `code`: `SpecLimitError` (`SPEC_TOO_LARGE`, `SPEC_TOO_DEEP`, `SPEC_LIMIT_EXCEEDED`) and
  `SpecUnsafeTextError` (`SPEC_UNSAFE_TEXT`).
- `long_aliases` are checked for shape, length and reserved names, not the name alphabet (L4).
- S3: a message still quotes some argument text, which the contract never does. Quoted text is
  escaped and at most 66 characters: one dash and one character of an unknown single-dash
  token; an unknown `--name` when it has an attached `=value` (never the value) or a declared
  flag is near enough to suggest; and an unknown command, up to its first `=`, unless an
  unknown flag came before it (it may be that flag's value). Otherwise the message gives only
  the argument's position and length. `ParseError.value` carries the whole raw argument for the
  caller (the contract's diagnostics hold ids and positions only).
- **Stricter than the contract:** every `Default_Ignorable_Code_Point` (zero-width characters,
  soft hyphen, fillers, variation selectors, tags), U+061C, U+2028, U+2029, U+FFF9 to U+FFFB and
  lone surrogates are refused in spec strings as well. Recommended for the contract.
- Limits are defaults a caller may override; the contract fixes them. Every spec string is held
  to 1024 bytes, and `value_name` and `display_name` to the 64-byte name limit.
- An oversized command line is a `ParseErrors` of type `argv_limit_exceeded`, and a path value
  with no `pathKind` one of type `path_check_unavailable`, not `CliError`s.
- TypeScript's `pathKind` has a fourth answer, `"other"`, treated as the wrong kind.
- The 1 MiB help limit is not checked; it follows from the other limits at their defaults.

### Defects

| # | Current behaviour | File:line | Contract | How known |
|---|---|---|---|---|
| D1 | **Fixed (#22609).** Was: An argument can be used twice: with global `v`, `m` (takes a value) and command `sub`, `-vm sub` sets `m="sub"` **and** routes to `sub`. Routing and scanning are two passes that disagree | `parser.ts:363-399`, `421-455`, `552-560` | one reading per argument | observed |
| D2 | **Fixed (#22609).** Was: A command after a bare or valued optional-enum flag is missed (`-c sub`, `--c off sub` fail with `too_many_arguments`) | `parser.ts:424-430`, `434-452` | routed | observed |
| D3 | **Fixed (#22609).** Was: A flag with id `__proto__` is reported as "specified more than once" on first use. Id `constructor` likewise; when absent it is missing from `flags`. An argument with id `__proto__` is silently lost | `parser.ts:965-978`, `992-1004`; `positional-resolver.ts:350` | `SPEC_BAD_NAME` (CWE-1321). Observed effect is on the result object only, not global pollution | observed |
| D4 | **Fixed (#22609).** Was: Two flags may share a long or short name; the second is silently unreachable. A local flag reusing a global **id** is silently dropped | `spec-loader.ts:221-233`; `token-classifier.ts:166-176`; `parser.ts:1028-1035` | `SPEC_AMBIGUOUS_FLAG`, `SPEC_DUPLICATE_ID` | observed |
| D5 | **Fixed (#22609).** Was: A flag requiring itself throws a plain `Error` from `directed-graph`, not `SpecError` | `spec-loader.ts:573-582` | `SPEC_REQUIRES_CYCLE` | observed |
| D6 | **Fixed (#22609).** Was: A `requires` cycle among global flags loads at the root | `spec-loader.ts:176-177` | `SPEC_REQUIRES_CYCLE` | observed |
| D7 | A root exclusive group naming a global flag is refused, although the format allows it | `spec-loader.ts:167-171` | loads | observed |
| D8 | **Fixed (#22609).** Was: A `count` flag marked `repeatable` is never "present": its conflicts, requirements and groups are ignored | `flag-validator.ts:230-232` | present when counted | observed |
| D9 | **Fixed (#22609).** Was: `--b=false` on a boolean yields the string `"false"`; `--c=abc` on a count yields `"abc"`; `--version=x` returns a result with flag `__builtin_version="x"` | `positional-resolver.ts:66-74`; `parser.ts:660-694` | `UNEXPECTED_VALUE` | observed |
| D10 | **Fixed (#22609).** Was: `--n=` and blank give integer or float `0`; `0x10` gives 16; `1e3` gives 1000; `Infinity` is a float | `positional-resolver.ts:88-135` | `INVALID_VALUE` | observed |
| D11 | A variadic argument with a list default returns it nested: `[["."]]` | `positional-resolver.ts:532-533` | `["."]` | observed |
| D12 | A repeatable flag ignores its `default` | `parser.ts:993-995` | the default applies | observed |
| D13 | **Fixed (#22609).** Was: `long_aliases` (in the v1.0 format, used by one repository spec) is not implemented | `spec-loader.ts:322-345` | resolves | observed |
| D14 | **Fixed (#22609).** Was: `subcommand_first` is accepted and does nothing; `unknown_command` is never produced | `parser.ts:812-822`; `spec-loader.ts:199` | `UNKNOWN_COMMAND` | observed |
| D15 | Traditional mode treats a one-character first argument (`tar t`) as positional | `parser.ts:526-545` | a flag | observed |
| D16 | **Fixed (#22609).** Was: `-h` inside a stack (`-lh`) sets `__builtin_help=true` and shows no help | `parser.ts:720-732`, `895-929` | help | observed |
| D17 | **Fixed (#22609).** Was: A default_when_present flag that is not last in a stack (`-cl`) reports "l is not an enum value", against v1.1 §2.5 | `parser.ts:895-929`, `token-classifier.ts:279-286` | default, stack goes on | observed |
| D18 | `help` of an unknown command path prints it back as if it existed | `help-generator.ts:216-232`, `246-248` | `UNKNOWN_COMMAND_PATH` | observed |
| D20 | **Fixed (#22609).** Was: In a stack that starts with a boolean, the characters after a value-taking flag are dropped: with boolean `v` and string `m`, `-vmfoo bar` gives `m="bar"` and "foo" vanishes | `token-classifier.ts` `_tryStack` | the flag takes the rest | observed |
| D19 | `loadFromObject` returns the first spec it cached, whatever it is given next | `spec-loader.ts:110-116` | `load` depends only on its argument | read |
| D21 | Missing dependency diagnostics follow breadth-first `requires` traversal. Reversing an 18-element `requires` list changes which two diagnostics fall outside the 16-diagnostic cap, with identical flag declarations. | `flag-validator.ts:141-156`; `parser.ts:408-409` | constraint diagnostics in spec declaration order | observed |

### Security and resource bounds

| # | Current behaviour | File:line | Contract |
|---|---|---|---|
| S1 | **Fixed (#22609).** Was: **No limit on anything.** One unknown flag of 100 000 characters against 300 flags took 14.3 s (Levenshtein table per candidate); 10 000 unknown flags took 9.9 s and 40 000 took 36.9 s, with a 1 MB error message | `parser.ts:85-126`, `622`, `832`; `errors.ts:177-182` | section 4 limits, 16 diagnostics, no suggestion above 66 bytes |
| S2 | **Fixed (#22609).** Was: 20 000 nested commands, or a 20 000-long `requires` chain, overflow the stack; `validateSpecObject` returns "Maximum call stack size exceeded" | `spec-loader.ts:424-511`, `566-582` | `SPEC_TOO_DEEP`, `SPEC_LIMIT_EXCEEDED` |
| S3 | **Fixed for values (#22609)**; names, see above. Was: Errors repeat what was typed: values (`Invalid integer for "n": 'hunter2'`), enum values, unknown flags including raw escape bytes, and file paths | `positional-resolver.ts:94,116,131,161,170,207`; `parser.ts:625,676,702,738,758,835` | diagnostics carry spec ids and positions only (CWE-209) |
| S4 | **Fixed (#22609).** Was: Spec strings reach help and errors unescaped, terminal escapes included; a flag id with `\u001b[2J` appears raw in the spec error | `help-generator.ts:112,122,147,356-358`; `spec-loader.ts:229,288` | `SPEC_UNSAFE_TEXT` (CWE-150) |
| S5 | **Fixed (#22609)** for the core; the Node bridge `node.host.ts` is declared. Was: The package reads files and stats paths, while `required_capabilities.json` says it needs no filesystem | `spec-loader.ts:35,91`; `validate.ts:44`; `positional-resolver.ts:41,156,180` | text in; paths judged only by the injected `pathKind` |
| S6 | **Fixed (#22609)**, except that the message names the spec path and errno. Was: `validateSpec` returns the file path and the JSON parser's message, which quotes file content | `spec-loader.ts:93-96`; `validate.ts:105-110` | a bare `SpecError` |

### Leniency and shape

| # | Current behaviour | File:line | Contract |
|---|---|---|---|
| L1 | Unknown keys ignored (`flgs`, `__proto__`, `arg.min`, `arg.max`) | `spec-loader.ts:123-195`, `374-421` | `SPEC_UNKNOWN_FIELD` |
| L2 | Duplicate JSON keys: last one wins | `spec-loader.ts:92` | `SPEC_DUPLICATE_KEY` |
| L3 | Wrong types silently become defaults; `enum_values` of numbers accepted; `null` items give a `TypeError` text | `spec-loader.ts:137-150`, `224`, `277-345` | `SPEC_WRONG_TYPE` |
| L4 | Names unchecked (`short: "ab"`, `long: "a=b"`, command `-x`) | `spec-loader.ts:277-284`, `466-476` | `SPEC_BAD_NAME` |
| L5 | `default` never checked against its type | `spec-loader.ts:330,416` | `SPEC_BAD_DEFAULT` |
| L6 | `required_unless_flag` references unchecked; `variadic_min` may exceed `variadic_max`, or be negative | `spec-loader.ts:389-420` | `SPEC_UNKNOWN_REFERENCE`, `SPEC_BAD_ARGUMENTS` |
| L7 | requires+conflicts, self-conflict and one-member groups load | `spec-loader.ts:235-262`, `514-554` | `SPEC_CONTRADICTION` |
| L8 | **Fixed (#22609).** Was: A user flag with long `help` loads and is unreachable | `parser.ts:604-611` | `SPEC_AMBIGUOUS_FLAG` |
| L9 | Guesses how many leading argv entries to drop (1 or 2) | `parser.ts:246-265` | arguments only, no program name |
| L10 | `flags` contains `__builtin_help`; `explicitFlags` repeats ids and lists built-ins | `parser.ts:939-949`, `1062-1098` | declared ids only, each once |
| L11 | Error types are free strings, spec errors are prose, and only English messages distinguish spec failures | `errors.ts:87-142` | closed `SpecError`, `CliError`, `Problem` |
| L12 | `TokenClassifier`, `PositionalResolver`, `coerceValue`, `FlagValidator`, `HelpGenerator` are public | `index.ts:57-60` | three ports |
| L13 | **Fixed (#22609).** Was: `file` and `directory` values are checked with `statSync`; nothing can be injected, and nothing is refused when there is no checker | `positional-resolver.ts:152-200` | the injected `pathKind`, or refusal (P28) |

`program` is the spec `name` in both; cli-builder-spec §7 says `argv[0]`, which no longer reaches
the library, so the spec needs that amendment.

## Adapter run

This run and the gap analysis below predate the #22609 fixes and have not been repeated.

A throwaway adapter (not committed; type conversion only) ran the operation examples against the
package. TypeScript has no error codes for specs, so a load rejection **passes on any refusal**,
which flatters it; parse rejections compare only the list of problem names.

| Group | Pass | Fail |
|---|---|---|
| load, should be accepted | 3 | 1 (D7) |
| load, should be refused | 16 | 27 |
| parse | 22 | 25 |

Not run: the examples that pass a `pathKind` table (nothing can be injected into the package),
the UTF-8 example (a JavaScript string cannot hold it), the two `help` examples, the
oversized-spec example, and every claim. The two "no `pathKind`" refusals run and fail: the
package looks at the file system itself. The 21 model-only examples are evaluated by the Warrant
checker and are all true.

## Effect on the repository's specs

353 specs on `main` were checked by a throwaway script against the strict loading rules (an
approximation of the contract, not an implementation of it). **16 would be refused**:

- 12 declare `min`/`max` on arguments, which is silently ignored today, so their constraint has
  never been enforced (the `basename`, `dirname` and `seq` specs);
- 3 Ruby specs (`cat`, `echo`, `wc`) have arguments with no `type`; TypeScript refuses them already;
- 1 (`code/specs/mosaic-compile.json`) has a control character in a description.

Separator defaults of TAB and LF are real, so the contract allows them in `default` only.

## VER gap analysis (VER00 §3)

Measured 2026-12-23 on `origin/main` with the package's vitest and v8 coverage (`--coverage.include=src/*.ts`):
14 test files, 460 tests, all passing.

| Measure | Today | Bar (P11) |
|---|---|---|
| Lines | 95.91% (869/906) | 95% — met, not gated |
| Branches | **92.08%** (605/657) | 95% — **not met**, at least 20 more branches |
| Statements / functions | 95.66% / 98.01% | — |
| Gate in `vitest.config.ts` | lines 90 only | lines and branches 95 |

Since #22609 `cli-builder-test-cli` holds every source file to 95% lines and 95% branches. The
E5 bounds row below predates the limits: they now exist, with work counters and tests.

Lowest files by branches: `validate.ts` 50%, `token-classifier.ts` 88.9%, `parser.ts` 89.2%,
`positional-resolver.ts` 89.5%, `flag-validator.ts` 90.9%. Another task is moving these tests to
`cli-builder-test-cli`; the figures are the baseline it must not fall below.

| Rung | State | Missing |
|---|---|---|
| E0 audit | **not done** | a registry audit; `required_capabilities.json` is wrong (S5); no analyzer run |
| E1 unit | unit tests pass, but none is generated from this file | an adapter or generator; the defects above |
| E2 integration | not assessed | the language has no `scenario`; the composer (file read, path probe) needs tests against its host contracts |
| E3 property | **none** | `typescript/pbt` runs of the 12 claims; generators for specs and arguments |
| E4 fuzz | **none** | `typescript/fuzz` targets for `load` and `parse`, with a seed corpus and KILN22 §10.6 minimums |
| E5 proof | **none** | no TypeScript proof tooling |
| E5 bounds | **none**; S1 and S2 show they are violated | limits in code, work counters, tests at each limit |
| Microbenchmarks | **none** | `load` of the largest real spec; `parse` at the argument limits |

## CWE matrix

In the style of KILN22 §10.5. Status is **excluded**, **discharged** or **open**; nothing here has
been discharged. "(c)" is the test still to be written, with the bug to plant.

| Class | (a) By construction (contract) | (b) Proved | (c) To test, and the planted bug | (d) Residual | Row |
|---|---|---|---|---|---|
| CWE-20 input validation | closed spec schema, typed values | none | every rejection example; drop one check | semantic validity is the consumer's | open (L1–L7; D9 and D10 fixed) |
| CWE-22 path traversal | the library opens nothing | none | analyzer: plant a `node:fs` import | consumers decide which paths are allowed | core opens nothing (S5 fixed); analyzer still to run |
| CWE-88 argument injection | one reading per argument, `--` | none | property: a consumed value never routes; restore two-pass routing | forwarding values to subprocesses | D1 fixed; property test still to write |
| CWE-94, 78, 89, 79 | no eval, process, database or markup | capability audit | analyzer: plant `eval` | analyzer is static | open until the analyzer runs |
| CWE-116/150 output escaping | spec control characters refused | none | property over help bytes; remove the check | parsed values are raw: consumers escape | tested (S4 fixed); property test still to write |
| CWE-190, 681, 704 numbers | safe-integer range, decimal grammar, checked defaults | none | boundary and grammar matrix; use `Number()` again | hostile `valueOf` from JavaScript callers | **open, tested, exempted** once tested (P9) |
| CWE-200/209 error leaks | bare codes; no argument text | none | non-interference property; interpolate a value | lane stack traces | values removed and tested (S3, S6); some unknown names still quoted |
| CWE-367 check-to-use | `pathKind` gives one observation | none | not testable in the library | the file can change after the probe; use no-follow handles at use | open, residual by design |
| CWE-400, 407, 770 resources | section 4 limits | none | tests at and one past each limit; work counter on `parse`; remove the suggestion cap | counters miss uncounted work | open, tested, exempted (P9): limits and work counters exist (S1) |
| CWE-409 decompression | nothing is decompressed | n/a | — | — | excluded |
| CWE-502 deserialization | plain JSON; data chooses no class or code | none | malformed-JSON fuzz | — | open |
| CWE-674 recursion | depth limits | none | 9-deep commands, 33-deep JSON; recursion rule | mutual recursion escapes the analyzer | limited and tested (S2 fixed) |
| CWE-835 infinite loop | bounded walks | none | termination fuzz | engine defects | open |
| CWE-843 type confusion | typed results | none | non-strings from JavaScript callers | — | open |
| CWE-1321 prototype pollution | reserved names refused; list results | none | specs and arguments named `__proto__`; return a `{}` map | lane-built objects need `Map` or null prototypes | D3 fixed and tested |
| CWE-1333 ReDoS | no regex from spec or argument; the source has none today | none | analyzer rule: plant `new RegExp(spec…)` | a future `pattern` field | holds by reading; open until a rule checks it |
| CWE-208 timing | no constant-time claim | none | — | secrets given as arguments are also visible to other processes | open, documented |
| CWE-125, 787, 415, 416, 476 memory | garbage-collected, no FFI | none | analyzer | engine defects | open until the analyzer runs |

## Open questions

| # | Question | The contract today | Recommendation |
|---|---|---|---|
| Q1 | Should `load` also accept an already-parsed value? | text only, so duplicate keys, size and depth can be judged | Keep text only |
| Q2 | cli-builder-spec §3 says `file`/`directory` must exist at parse time. Who looks? | the injected `pathKind`, refused without one | **Answered by P28** ("Inject a pathKind function"). Follow-up: amend cli-builder-spec §3 |
| Q3 | Integer range: v1.1 says int64; TypeScript stops at 2^53−1 | ±(2^53−1) in every language | Keep one range everywhere, and amend v1.1 |
| Q4 | Refuse unknown keys, given 12 real specs use `min`/`max`? | refused | Yes; migrate them to `variadic_min`/`variadic_max` in the change that makes TypeScript strict, or drop them |
| Q5 | Should `-mVALUE` work for an optional-enum flag? v1.1 §2.5 is silent; TypeScript accepts it | no: the rest of the token is more stacked flags | Keep; `--long=value` or the next argument is unambiguous |
| Q6 | May a flag claim the short `h`? | yes; it replaces built-in `-h`, `--help` stays | Keep: `ls -h` and `df -h` need it |
| Q7 | Are the limits right? | section 4 | Adopt; every one is above the largest real spec (name length is closest: 41 of 64) |
| Q8 | One `help` op, or help only through `parse`? | both | Keep `help`: composers print it after a usage error |
| Q9 | Should a secret-typed flag exist? | no | Later contract version; meanwhile consumers should not take secrets as arguments |
| Q10 | When may a second `pattern` (regex) feature from spec §13 land? | not in this version | Only with a linear-time engine and a length limit |

## Checking the file

The file parses and checks with `coding_adventures_warrant_grammar` (188 declarations: 22 models,
3 operations, 125 examples, 12 claims). The repository's sweep over `code/specs/contracts/` comes
with the lz77 contract (PR #22598); until that merges, no required CI job reads this file.

Not expressible today, so recorded and not faked: no iteration in models (no reference tokeniser,
loader or help renderer); no text type (spec JSON in examples is hex, with the JSON in a comment);
no `port`, `promise` or `refine`; no error enum as a record field; no `match` on variants. Only
the minimal help layout is pinned byte for byte; the rest follows cli-builder-spec §9.
