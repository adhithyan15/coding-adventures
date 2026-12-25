# The state machine contract (`state-machine.warrant`)

[`state-machine.warrant`](state-machine.warrant) is the machine-readable contract for the
automata of [F01](../../F01-state-machine.md), in any language. It describes the API as it
**should** be. It is not yet implemented by any package: the reference package,
[`typescript/state-machine`](../../../packages/typescript/state-machine/), differs as recorded
below.

Owner decision P25 (2026-12-23): "we probably would have to model things through Warrant as
well and then check them in as well. And we probably have to get all of those to meet VER
backlog". This file is the first of those two steps.

## What it covers

| Port | Operations | TypeScript today |
|---|---|---|
| DfaFactory | `dfa_admit`, `dfa_admit_with` | `new DFA` |
| DfaRunner | `dfa_step`, `dfa_run`, `dfa_run_with`, `dfa_accepts` | `process`, `processSequence`, `accepts` |
| DfaAnalysis | `dfa_reachable`, `dfa_is_complete`, `dfa_diagnose` | `reachableStates`, `isComplete`, `validate` |
| DfaRenderer | `dfa_to_dot`, `dfa_to_table`, `dfa_to_ascii` | `toDot`, `toTable`, `toAscii` |
| Minimizer | `minimize` | `minimize` |
| NfaFactory, NfaRunner | `nfa_admit`, `nfa_admit_with`, `nfa_closure`, `nfa_step`, `nfa_run`, `nfa_accepts` | `new NFA`, `epsilonClosure`, `process`, `processSequence`, `accepts` |
| NfaConverter, NfaRenderer | `nfa_determinize`, `nfa_determinize_with`, `state_set_name`, `nfa_to_dot` | `toDfa`, `stateSetName`, `toDot` |
| PdaFactory, PdaRunner | `pda_admit`, `pda_admit_with`, `pda_start`, `pda_step`, `pda_run`, `pda_run_with`, `pda_accepts` | `new PushdownAutomaton`, `process`, `processSequence`, `accepts` |
| ModalFactory, ModalRunner | `modal_admit`, `modal_start`, `modal_process`, `modal_switch` | `new ModalStateMachine`, `process`, `switchMode` |

**Shape.** Definitions and positions are values. There are no mutable machine objects, so
`reset`, `currentState`, `currentMode` and the retained `trace`/`modeTrace` have no operation: a
caller keeps the position and the traces it wants. `transitionKey` is not part of the contract
(rules are records), and `action` callbacks become action names. A TypeScript binding may keep
classes, as long as it keeps no unbounded history and hands out no mutable internals.

It takes no host capability: no clock, file, stream, randomness or callback (CLAUDE.md rules
16-19). `required_capabilities.json` of the package correctly lists none.

## Bounds

| Limit | Ceiling and default | Error |
|---|---|---|
| states / symbols per alphabet / rules | 4,096 / 256 / 65,536 | SM-014, 015, 016 |
| one name / all names of a definition | 4 KiB / 4 MiB | SM-017, 018 |
| modes / mode switches / symbols pushed by a rule | 64 / 4,096 / 16 | SM-019 (modes), SM-016 (switches), SM-020 |
| input symbols | 1,048,576 | SM-021 |
| PDA stack depth / end-of-input moves | 65,536 / 65,536 | SM-022, 023 |
| NFA trace members | 1,048,576 | SM-024 |
| rules examined (NFA run and conversion) | 16,777,216 | SM-025 |
| determinised states | 4,096 | SM-014 |
| table cells / rendered bytes | 65,536 / 4 MiB | SM-026 |

Callers may lower the definition limits, the DFA input budget, the conversion budgets and the
PDA run budgets; raising one above its ceiling, or passing 0, is `INVALID_LIMIT`. These numbers
are proposals (open question Q1).

## Divergences: TypeScript today against the contract

Line numbers are in `code/packages/typescript/state-machine/src/` at the commit this was written
against. "Run" means observed by executing the package; "read" means found by reading it.

### Wrong answers and hangs

B1 to B8 were fixed in `typescript/state-machine` (issue #22603), each with a regression test in
`state-machine-test-cli`. Line numbers elsewhere in this file, and the 74-example table below,
still describe the package before those fixes.

A second slice of #22603 then closed the items below. The B, U and L tables are
kept as the record of what was found; this table and the "still differs" column
say where the package is now.

| Item | Now in `typescript/state-machine` | Still differs from the contract |
|---|---|---|
| U1 | `toDfa` stops at 4,096 states and 16,777,216 units of work; `toDfa(options)` may lower both | work counts 1 per rule looked at plus 1 per target, so it is stricter than "rules examined"; `nfa_run` has no work or trace budget |
| U2 | documented as Moore refinement, with its cost (F01 too); refused past a work budget of states x symbols per round | not Hopcroft, so some machines inside the size limits (long chains) exceed the budget |
| U3 | a PDA trace entry keeps one node of a shared stack; `stackAfter` is built when read | the trace still grows for the life of the object |
| U4 | names (4 KiB, 4 MiB together), states (4,096), alphabets (256) and PDA stack depth (65,536) are limited | no limit on rules, modes, push length, input length or retained traces |
| U5 | 65,536 cells and 4 MiB of output: `TABLE_LIMIT_EXCEEDED` | |
| U6 | `validate` lists at most 100 names or pairs per warning, escaped | it returns strings, not the structured diagnosis |
| L1 | `StateMachineError`: an `SmError` code and a fixed message | the offending value is kept in a non-enumerable `value` field, which the contract's bare cases do not have |
| L2 | an unnamed action is recorded as `null` | callbacks still exist |
| L4, L5 | getters return read-only copies; trace entries and rules are frozen | L6 (modal machines share the caller's `DFA` objects) is open |
| L7 | `""` and lone surrogates are refused in every name | an empty alphabet is still accepted |
| L12 | DOT quotes and escapes, other control characters as `\\x` escapes; the ASCII table also escapes bidi marks, line separators, `U+2502` and the backslash | `toTable` still uses `\u2014` for a missing rule |
| L14 | returned order is by UTF-8 bytes | |

Also open: L3, L8 to L11, L13 (`ACTIONS_NOT_PRESERVED`) and U7. The order
in which two faults of one definition are reported is not yet the contract's in
every case. B1's sort order and B2's error type are now as specified, and B7's
name checks are complete.

| # | Was | Now | What still differs from the contract |
|---|---|---|---|
| B1 | `toDfa` fused `{"a,b"}` and `{"a","b"}` | set names are escaped as specified | names still sort by UTF-16 units (L14) |
| B2 | `minimize` fused a merged class with a state of the same name | throws `NAME_COLLISION` | a thrown `Error`, not the enum |
| B3 | `processSequence` looped on an end-of-input cycle until out of memory | loop detected, or 65,536 moves: `EpsilonLimitError` | the input symbols already read stay applied (L10) |
| B4 | `accepts` cut the loop at `rules + 1` and gave a verdict | same planner and same error as `processSequence` | the budget cannot be lowered by a caller |
| B5 | PDA rules unvalidated | unknown states and symbols refused; rules copied | push length and duplicate names unchecked |
| B6 | input `"\0null"` fired an epsilon rule | the rule index cannot be spelled by a string | `process` of an unknown symbol is "no transition", not `UNKNOWN_SYMBOL` (L11) |
| B7 | NUL in names let two pairs share a key | NUL refused; a key needs exactly one separator | `""` and name sizes unchecked |
| B8 | `minimize` not minimal for partial DFAs | trim result, as specified | Moore refinement, not Hopcroft (U2) |

### Unbounded or superlinear

| # | TypeScript today | Where | Contract |
|---|---|---|---|
| U1 | Subset construction has no ceiling: 18 NFA states give 131,072 DFA states (about 4 s), doubling per state (CWE-400, CWE-407) | `nfa.ts:433-515` | 4,096 states, work budget |
| U2 | `minimize` claims Hopcroft O(n log n); it is pass-by-pass refinement that rebuilds a map of all states for every group. A 2,000-state chain took 0.85 s, about 4x per doubling | `minimize.ts:104-126`, 219-225 | Hopcroft, `steps` bound |
| U3 | Every PDA trace entry copies the whole stack: 5,000 pushes retain 12.5 million entries (quadratic memory) | `pda.ts:286-293` | a trace holds rule indices |
| U4 | No limit on states, symbols, rules, name sizes, input length, stack depth or retained traces; traces grow for the life of the object | `dfa.ts:341`, `pda.ts:286`, `modal.ts:226-230` | ceilings above; no retained history |
| U5 | `toAscii` spreads all cells into `Math.max` and throws `RangeError` at 2,000 states by 100 symbols | `dfa.ts:612-626` | `TABLE_LIMIT_EXCEEDED` |
| U6 | `validate` builds one string naming every missing pair; errors sort and join whole alphabets | `dfa.ts:516-527`, 311-314 | structured, bounded |
| U7 | Reachability uses `queue.shift()` (quadratic for wide graphs) | `directed-graph/src/graph.ts:736-737` | `steps` bound; belongs to the directed-graph contract |

### Leniency, leaks and mutability

| # | TypeScript today | Where | Contract |
|---|---|---|---|
| L1 | Error text echoes state and event names and whole alphabets (CWE-209) | `dfa.ts:154-206`, 310-323, 396-399; `nfa.ts:146-184`, 312-315; `pda.ts:174-206`, 325-327 | bare error cases |
| L2 | An unnamed action's **source code** is stored in the trace (`String(action)`) | `dfa.ts:329-332` | actions are names |
| L3 | An action runs before the step is recorded; it can re-enter the machine | `dfa.ts:328-345` | no callbacks |
| L4 | `states`, `alphabet`, `accepting`, `currentStates` and `process` return internal sets; editing them changes the machine | `dfa.ts:242-268`, `nfa.ts:223-245`, 331; `pda.ts:221-233` | values |
| L5 | PDA rules and `stackPush` arrays are stored by reference; a caller can edit them after validation | `pda.ts:195`, 201-210 | values |
| L6 | `ModalStateMachine` shares the caller's `DFA` objects (one DFA under two modes shares state), does not reset the initial mode, and `activeMachine` hands it out | `modal.ts:140`, 171-173, 223 | positions are values; start at initial |
| L7 | An empty alphabet is accepted although the constructor says it must be non-empty; a DFA may use `""` as a symbol | `dfa.ts:128`, 148-153 | `EMPTY_ALPHABET`, `INVALID_NAME` |
| L8 | Duplicate rules cannot be seen: `Map` and `Set` arguments overwrite them | constructor signatures | `DUPLICATE_TRANSITION` |
| L9 | `accepts` returns false at a dead end without checking the remaining symbols, so whether an unknown symbol throws depends on the rules | `dfa.ts:392-409`, `nfa.ts:386-389`, `pda.ts:372-382` | whole input validated first |
| L10 | `processSequence` fails part way and leaves the machine advanced | `dfa.ts:364-370`, `pda.ts:343-347` | all or nothing |
| L11 | PDA `accepts` of an unknown symbol is `false`, not an error; `process` does not check the alphabet | `pda.ts:323-330`, 366-382 | `UNKNOWN_SYMBOL` |
| L12 | DOT output does not escape names (statement injection, CWE-116); the table's missing marker `—` is a legal state name | `dfa.ts:549`, 556-590, 685; `nfa.ts:532-575` | escaping; `Option` cells |
| L13 | `minimize` drops actions silently | `minimize.ts:186-192` | `ACTIONS_NOT_PRESERVED` |
| L14 | Set names sort by UTF-16 code units, not UTF-8 bytes (differs for astral characters) | `nfa.ts:593`, `minimize.ts:145` | byte order (read) |

## Checking the file

The Rust checker (`coding_adventures_warrant_grammar`: parse, `check_warrant`, ground
evaluation) accepts it: 312 declarations. It declares 1 error enum (26 cases), 19 records, 34
operations, 86 examples and 10 claims. 12 examples use only models and evaluate true; 74 call
operations and need a binding.

A throwaway Node adapter (not checked in) ran those 74 against the TypeScript package and
against a throwaway strict reference written from the contract:

| Group | Reference: pass / fail | TypeScript: pass / fail / no counterpart |
|---|---|---|
| DFA (with DOT) | 31 / 0 | 18 / 7 / 6 |
| NFA and set names | 14 / 0 | 6 / 4 / 4 |
| Minimisation | 4 / 0 | 1 / 3 / 0 |
| PDA | 18 / 0 | 9 / 7 / 2 |
| Modal | 7 / 0 | 4 / 0 / 3 |
| **Total** | **74 / 0** | **38 / 21 / 15** |

"No counterpart" means the TypeScript API cannot express the call (budgets, a step from a given
position). The reference shows the vectors agree with one reading of the prose; it is not a
verified implementation. `dfa_to_ascii`, `nfa_to_dot` and `dfa_run_with` success have no
example. The claims were type-checked, not run.

## VER gap analysis (VER00 section 3)

No rung is declared live here; which rungs are live is policy.

Measured today on `origin/main` (Node 22.23.5, 157 tests, all passing, `test-bootstrap` built
with a local `tsc`):

| File | Line % | Branch % | Function % |
|---|---|---|---|
| `dfa.ts` | 100.00 | 94.00 | 100.00 |
| `minimize.ts` | 98.05 | 91.18 | 100.00 |
| `modal.ts` | 100.00 | 100.00 | 100.00 |
| `nfa.ts` | 99.49 | 94.62 | 100.00 |
| `pda.ts` | 96.83 | 90.38 | 82.35 |
| `types.ts` | 100.00 | 100.00 | 100.00 |
| **All loaded files** | **99.07** | **93.81** | **95.89** |

`index.ts` is loaded by no test, so it is absent from the figures. The package gate is
`--test-coverage-lines=80` only. The 95% branch target is missed overall and in four files. The
tests are being moved to `code/programs/typescript/state-machine-test-cli` (P24, P25); re-measure
there.

| Rung | Today | Missing |
|---|---|---|
| E0 audit | `required_capabilities.json` with no capabilities | analyzer run; one row per weakness-registry class (VER15, VER15a) |
| E1 unit | 157 tests, 80% line gate | 95% line and branch gate; this file's examples through a binding |
| E2 integration | none | tests through the built public export (no host service to integrate with) |
| E3 property | none | the claims on `typescript/pbt` with shrinking; language-preservation claims need automaton generators |
| E4 fuzz | none | `typescript/fuzz` campaigns over admission, runs, conversion, renderers |
| E5 proof | none, `not-live` | a TypeScript front end to the Warrant IR; reference models need WX-D2 (`fold`, `all`) |
| E5 bounds | none in code | implement the ceilings; then measure against the `bound` rows, which are unproved |
| E6 native/UI | not applicable | |
| Benchmarks | none | VER07f: determinisation, minimisation and run cost with deterministic work counts |

## CWE matrix

Status words follow VER15a: **excluded**, **discharged**, **open**. Nothing is discharged: no
binding exists. Each test names the bug to plant as its negative control.

| Class | By construction (contract) | Tested today, and the plant | Residual | Status |
|---|---|---|---|---|
| CWE-20 input validation | admission order; bare errors | constructor tests only; plant: skip the PDA target check | PDA unvalidated (B5) | open |
| CWE-116 injection into DOT / terminal | renderer rules | none; plant: remove quote escaping | other consumers' escaping | open |
| CWE-150 control sequences | ASCII table escapes controls | none; plant: emit a raw ESC | | open |
| CWE-209 error leaks input | enum without payload | none; plant: interpolate a name | stack traces | open |
| CWE-400 / 770 exhaustion | ceilings on every list and run | none; plant: check a limit after allocating | many machines held by a caller | open |
| CWE-407 algorithmic complexity | work budget, Hopcroft | none; plant: rescan all rules per state, with a counter | the counter sees only counted work | open |
| CWE-835 infinite loop | move budget | none; plant: drop the budget check | | open |
| CWE-674 recursion | no recursion needed | analyzer rule; plant: a self-call | mutual recursion undetected | open |
| CWE-694 duplicate identifier / collision | injective set names, `NAME_COLLISION` | none; plant: remove escaping | | open |
| CWE-471 / 374 mutable internals | values only | none; plant: return the internal set | JavaScript reflection | open |
| CWE-662 reentrancy | no callbacks | none | | excluded once callbacks are removed |
| CWE-1321 prototype pollution | names are data in maps | analyzer rule; plant: `obj[name] =` | holds today (read) | open |
| CWE-190 integer overflow | ceilings keep counts far below 2^53 | none | | open |
| CWE-208 timing | no secret operands by contract | none | run time depends on input; do not match secrets | excluded `no_secret_inputs` |
| CWE-22, 78, 89, 125, 787 | no paths, processes, queries or native memory | analyzer | engine defects | excluded once the analyzer confirms |

## Open questions

| # | Question | The file today | Recommendation |
|---|---|---|---|
| Q1 | Are the ceilings right? | table above | Accept; raise one only when a real consumer (lexer, `cli-builder`) needs it. |
| Q2 | May a caller keep action callbacks? | names only | Remove callbacks; effects are performed from the returned rule indices. |
| Q3 | PDA epsilon rules: end-of-input only, or textbook epsilon at any time? | end-of-input only, as the code does | Keep. The F01 parentheses machine has both `(q0,"(",$)` and `(q0,epsilon,$)`, which a textbook deterministic PDA forbids. Say so in F01. |
| Q4 | Does the PDA accept if any state along the end-of-input moves accepts? | only the last state | Keep the last state; it equals what `pda_run` returns. |
| Q5 | Should an empty alphabet be legal? It is valid theory | refused, as the DFA documentation says | Refuse; nothing in the repository needs it. |
| Q6 | Minimising a partial DFA removes dead states, so a later run reports `NO_TRANSITION` where a trap state was. Acceptable? | yes; complete inputs stay complete | Accept: `accepts` is unchanged. |
| Q7 | Set names: escaped `{a,b}` or opaque ordinals? | escaped | Keep escaped; ordinary names render as before. Nested conversions grow names, bounded by SM-017. |
| Q8 | Name classes: allow control characters as symbols? | only NUL refused | Keep: lexers need newline and tab as symbols; renderers escape. |
| Q9 | Should F01's "effectful transducers" be in this contract? | no; the TypeScript package has none | Leave for its own contract when a package implements it. |
| Q10 | 34 operations in one document; VER37 ports are not implemented | ports are comment groups | Split into `port` blocks when `v2 profile interface` exists. |

B1 to B8 are fixed (above); the rest waits for the hardening slice that binds the contract.
