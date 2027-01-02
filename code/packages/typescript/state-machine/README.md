# @coding-adventures/state-machine

Formal automata (DFA, NFA, PDA, Modal) for parsing, protocols, and hardware — with full execution tracing.

## What is this?

This library provides composable, traceable state machines covering the full spectrum of automata theory:

- **DFA** (Deterministic Finite Automaton) — exactly one transition per (state, input) pair
- **NFA** (Non-deterministic Finite Automaton) — multiple transitions, epsilon moves, subset construction to DFA
- **DFA Minimization** — partition refinement for the smallest equivalent DFA (trim for partial DFAs)
- **PDA** (Pushdown Automaton) — finite automaton + stack for context-free languages
- **Modal State Machine** — multiple DFA sub-machines with mode switching

## Where it fits in the stack

This is the TypeScript port of the Python `state-machine` package. State machines are the formal foundation for:

- Lexers/tokenizers (each token rule is a DFA)
- Protocol handlers (TCP state machine, HTTP request parsing)
- Hardware controllers (CPU pipeline stages, branch predictors)
- UI state management (modal editors, form wizards)

## Usage

```typescript
import { DFA, NFA, PushdownAutomaton, ModalStateMachine, minimize, transitionKey } from "@coding-adventures/state-machine";

// Turnstile DFA
const turnstile = new DFA(
  new Set(["locked", "unlocked"]),
  new Set(["coin", "push"]),
  new Map([
    [transitionKey("locked", "coin"), "unlocked"],
    [transitionKey("locked", "push"), "locked"],
    [transitionKey("unlocked", "coin"), "unlocked"],
    [transitionKey("unlocked", "push"), "locked"],
  ]),
  "locked",
  new Set(["unlocked"]),
);

turnstile.process("coin");        // "unlocked"
turnstile.accepts(["coin"]);      // true
turnstile.accepts(["coin", "push"]); // false

// NFA -> DFA conversion
const nfa = new NFA(/* ... */);
const dfa = nfa.toDfa();
const minimal = minimize(dfa);
```

## Limits and refusals

The numbers are the ceilings of the
[Warrant contract](../../../specs/contracts/state-machine/README.md). The
contract lists more limits than this package enforces yet; its README says
which are missing.

| Limit | Value | Error code |
|---|---|---|
| one name, including a merged set name | 4,096 bytes of UTF-8 | `NAME_LIMIT_EXCEEDED` |
| all names of one definition | 4,194,304 bytes | `DEFINITION_LIMIT_EXCEEDED` |
| states of a DFA, NFA or PDA | 4,096 | `STATE_LIMIT_EXCEEDED` |
| symbols in one alphabet (input or stack) | 256 | `SYMBOL_LIMIT_EXCEEDED` |
| PDA stack depth | 65,536 | `STACK_LIMIT_EXCEEDED` (`StackLimitError`) |
| PDA end-of-input moves | 65,536 | `EPSILON_LIMIT_EXCEEDED` (`EpsilonLimitError`) |
| states built by `toDfa` | 4,096 | `STATE_LIMIT_EXCEEDED` |
| work of `toDfa`: 1 per rule looked at, 1 per target | 16,777,216 | `WORK_LIMIT_EXCEEDED` |
| work of `minimize`: states x symbols per round | 16,777,216 | `WORK_LIMIT_EXCEEDED` |
| table cells / rendered bytes | 65,536 / 4 MiB | `TABLE_LIMIT_EXCEEDED` |

`nfa.toDfa({ maxStates, maxWork })` and
`minimize(dfa, { maxStates, maxSymbols, maxWork })` can lower these, never
raise them. `validate()` lists at most 100 names or pairs in a warning.

- A name (state, symbol, stack symbol, mode, trigger, action) must be a
  non-empty, well-formed string without NUL.
- A merged state is named `{a,b}`; backslash, comma and braces inside a member
  are escaped with a backslash, so two sets never share a name. `minimize`
  throws `NAME_COLLISION` if another state already has a merged name.
- Sets returned in order (set names, tables, warnings, DOT) are sorted by UTF-8
  bytes.
- `minimize` keeps a complete DFA complete. From a partial one it also drops
  trap states, leaving missing rules. It is Moore's partition refinement,
  O(states^2 * symbols) at worst, not Hopcroft's algorithm, so a machine that
  needs many rounds (a long chain) can use up the work budget.
- PDA rules may only name declared states and symbols. If the end-of-input
  moves loop or are too many, there is no verdict for the run.
- `toDot` quotes and escapes every name, control characters included.
  `toAscii` and `validate` also escape bidi marks, line separators, the column
  bar and the backslash.
- Each get of a set returns a new read-only copy.

## Control machines

A control machine is the life of something long-lived: a message, a job, a
pairing. Its definition is the `control/v1` profile of
[F07](../../../specs/F07-state-machine-markup-language.md) in `.states.json`
form, and its rules are the "Table Runtime" section of
[F01](../../../specs/F01-state-machine.md). The Rust crates read the same
definition, and both sides must produce the same vector file.

```ts
import {
  TableRun,
  check,
  checkBindings,
  definitionFromStatesJson,
} from "@coding-adventures/state-machine";

const definition = definitionFromStatesJson(source); // the caller reads the file
if (check(definition).length > 0) throw new Error("incomplete definition");

// For the lease machine of the Rust test fixtures.
const guards = { attempts_left: () => true, token_is_current: () => true };
const effects = {
  issue_token: () => {},
  requeue: () => {},
  report_stale: () => {},
  dead_letter: () => {},
};
checkBindings(definition, { guards, effects }); // one function per name

const run = new TableRun(definition);
const result = run.step("claim", (name) => guards[name as keyof typeof guards]());
if (result.ok) {
  // run.state has moved; the caller runs result.step.effects
} else {
  // unchanged: "refused", "blocked" or "unlisted"
}
```

- Rows of one (state, event) pair are tried in declaration order. The first
  with no guard, or whose guard the resolver answers `true` for, is taken.
- `check` returns every finding: unhandled or doubly handled pairs, guards
  with no fallback, shadowed rows, unreachable states, states with no path to a
  final one, unused guards and bad names. Accept a definition only with none.
- `toMermaid` and `diagramIsCurrent` draw it and detect a stale diagram.
  `vectorsJson` writes the shared vector file (at most 8 guards on one pair).
- A new run can start in any declared state, or be moved with
  `setCurrentState`, without running anything. The trace is off until
  `setTraceLimit(n)`.
- Machine, state, event, guard and effect names must match
  `[A-Za-z][A-Za-z0-9_-]{0,127}`, the same grammar as the Rust crates;
  anything else throws `INVALID_NAME`. A definition of the wrong shape throws a
  plain `Error` whose message starts with `control definition:`.
- The reader takes at most 256 KiB, 4096 states or list items and 16,384
  transitions or refusals, and refuses a repeated key. `check` and
  `vectorsJson` stop at 65,536 (state, event) pairs.

## Errors

Every refusal is a `StateMachineError` with a `code` (one of `SmError`) and a
fixed message that never repeats the input. The offending value is in
`error.value`, which is not enumerable, so logging the error does not print it.

```typescript
try {
  turnstile.process("kick");
} catch (error) {
  if (error instanceof StateMachineError && error.code === SmError.UNKNOWN_SYMBOL) {
    // error.value === "kick"
  }
}
```

In a DFA trace, `actionName` is the action function's name, or `null` if it has
none. A PDA trace entry's `stackAfter` is built from the shared stack each time
it is read, at a cost proportional to the depth. It is not enumerable, so
`JSON.stringify`, spreading and `structuredClone` leave it out; reading it for
every entry of a long trace costs the square of the length.

## Source files

`tsconfig.json` lists every source file by name under `"files"`. There is no
`include` glob: a new file is added to the list by hand, and a removed one is
taken out. `BUILD` runs `code/scripts/check_source_list.py`, which fails on a
file in `src/` that is not listed and on a listed file that is not there.

This hand-written list is interim. When the package joins Kiln (KILN22 slice 2
onward), its Kiln change-log declarations take the list over, as Kiln's input
record, with a tombstone for each removed file.

## Running tests

The tests live in
[`code/programs/typescript/state-machine-test-cli`](../../../programs/typescript/state-machine-test-cli);
this package's `BUILD` only builds and type-checks. See that program's `README.md`.

Warrant contract: pending (`code/specs/contracts/state-machine/`).
