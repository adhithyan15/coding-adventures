## Unreleased - limits, coded errors and read-only views

The rest of the resource and leak list of issue #22603.

**Added**

- `StateMachineError` with an `SmError` code on every refusal; `StackLimitError`;
  `toDfa({ maxStates, maxWork })`; `DFA.definitionBytes`; the limit constants.
- Limits from the Warrant contract: 4,096 bytes a name and 4 MiB of names a
  definition; a PDA stack of 65,536; 4,096 states and 16,777,216 rules examined
  in `toDfa`; 65,536 table cells and 4 MiB of rendered output.
- 4,096 states and 256 symbols a machine, checked at construction; a work
  budget for `minimize` (states x symbols per round, 16,777,216), with
  `minimize(dfa, { maxStates, maxSymbols, maxWork })` to lower the limits.

**Changed - these can break a caller**

- Error messages are fixed and no longer quote names or alphabets; match on
  `code`, and read `value` for the input. `EpsilonLimitError` is now a
  `StateMachineError`.
- Empty names and lone surrogates are refused.
- `states`, `alphabet`, `accepting`, `currentStates`, the PDA alphabets and the
  sets from `NFA.process`/`processSequence` are read-only; copy with
  `new Set(...)` to change one. Trace entries are frozen.
- An unnamed action is recorded as `actionName: null`, not as its source code.
- `PDATraceEntry.stackAfter` is a getter that builds a new frozen array on each
  read, so traces no longer use quadratic memory. It is not enumerable:
  `JSON.stringify`, spreading and `structuredClone` leave it out.
- `validate()` lists at most 100 names or pairs a warning, and escapes them.
- Ordered output (set names, tables, warnings, DOT) sorts by UTF-8 bytes.

**Fixed**

- DOT output escapes every name; a state called `__start` no longer merges with
  the start node. The ASCII table escapes control characters, bidi marks, line
  separators, the column bar and the backslash.
- `toDfa` drops symbol rules with no target and charges every rule it looks at,
  so empty rules can no longer make free work.
- `toAscii` no longer throws `RangeError` on large tables.
- `minimize` is documented as Moore's refinement with its real cost.
