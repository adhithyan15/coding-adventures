# @coding-adventures/starlark-vm

A Starlark bytecode virtual machine built on the GenericVM framework. This package transforms the generic, language-agnostic VM into a complete Starlark interpreter by registering 46 opcode handlers and 23 built-in functions.

## Where It Fits in the Stack

```
  Source Code       "x = 1 + 2\nprint(x)\n"
       |
  Lexer             [@coding-adventures/starlark-lexer]
       |
  Parser            [@coding-adventures/starlark-parser]
       |
  Compiler          [starlark-ast-to-bytecode-compiler]
       |
  Bytecode          CodeObject { instructions, constants, names }
       |
  >>> VM <<<        [@coding-adventures/starlark-vm]  <-- THIS PACKAGE
       |
  Result            { variables: { x: 3 }, output: ["3"] }
```

## Quick Start

```typescript
import { createStarlarkVM, executeStarlark, Op } from "@coding-adventures/starlark-vm";

// Option 1: One-call execution with a CodeObject
const code = {
  instructions: [
    { opcode: Op.LOAD_CONST, operand: 0 },
    { opcode: Op.LOAD_CONST, operand: 1 },
    { opcode: Op.ADD },
    { opcode: Op.STORE_NAME, operand: 0 },
    { opcode: Op.HALT },
  ],
  constants: [1, 2],
  names: ["x"],
};

const result = executeStarlark(code);
console.log(result.variables["x"]);  // 3

// Option 2: Manual VM creation for more control
const vm = createStarlarkVM();
vm.execute(code);
console.log(vm.variables["x"]);  // 3
```

## Features

### 46 Opcodes (organized by category)

| Category        | Opcodes |
|-----------------|---------|
| Stack           | LOAD_CONST, POP, DUP, LOAD_NONE, LOAD_TRUE, LOAD_FALSE |
| Variables       | STORE_NAME, LOAD_NAME, STORE_LOCAL, LOAD_LOCAL, STORE_CLOSURE, LOAD_CLOSURE |
| Arithmetic      | ADD, SUB, MUL, DIV, FLOOR_DIV, MOD, POWER, NEGATE, BIT_AND, BIT_OR, BIT_XOR, BIT_NOT, LSHIFT, RSHIFT |
| Comparisons     | CMP_EQ, CMP_NE, CMP_LT, CMP_GT, CMP_LE, CMP_GE, CMP_IN, CMP_NOT_IN |
| Boolean         | NOT |
| Control Flow    | JUMP, JUMP_IF_FALSE, JUMP_IF_TRUE, JUMP_IF_FALSE_OR_POP, JUMP_IF_TRUE_OR_POP |
| Functions       | MAKE_FUNCTION, CALL_FUNCTION, CALL_FUNCTION_KW, RETURN |
| Collections     | BUILD_LIST, BUILD_DICT, BUILD_TUPLE, LIST_APPEND, DICT_SET |
| Subscript/Attr  | LOAD_SUBSCRIPT, STORE_SUBSCRIPT, LOAD_ATTR, STORE_ATTR, LOAD_SLICE |
| Iteration       | GET_ITER, FOR_ITER, UNPACK_SEQUENCE |
| Module          | LOAD_MODULE, IMPORT_FROM |
| I/O             | PRINT |
| VM Control      | HALT |

### 23 Built-in Functions

type, bool, int, float, str, len, list, dict, tuple, range, sorted, reversed, enumerate, zip, min, max, abs, all, any, repr, hasattr, getattr, print

## Host isolation

Starlark programs are treated as untrusted input. The rules are in
[PY03](../../../specs/PY03-starlark-vm.md#host-isolation) and implemented in
`src/isolation.ts`:

- variables, attributes, dict keys, keyword arguments and `load()` symbols
  resolve only against own entries, so `__proto__`, `constructor` and
  `prototype` are ordinary names;
- only dicts have keys; built-ins, functions, iterators, host functions and
  host class instances are opaque;
- sequence indexes are integers;
- an instruction operand that picks a constant, name or local slot is a whole
  number in range, and a name is a string;
- values are turned into text without calling methods found on them.

What this does **not** cover:

- It is not a resource sandbox. The limits below are per value and per
  operation. There is no budget for a program as a whole: it can still loop
  for ever, keep many large values alive at once, `print` any number of times,
  or grow a dict one entry per loop iteration.
- A plain object injected by the embedder is a dict to the program: all its own
  entries are visible, and getters on it run. Inject data only.
- Result dicts can have own keys named `__proto__`. Copy them with spread or
  `Object.defineProperty`, not `Object.assign`.
- Returned dicts can carry own keys such as `toString` or `valueOf`. Do not
  call `String()` on them, or join or interpolate them: JavaScript would try to
  call that entry and throw. Use `starlarkRepr()`.
- `@coding-adventures/starlark-interpreter` builds its own VM by default, which
  does not use these handlers and does not have these guarantees.

## Limits

Each raises a `VMError`, never a host `RangeError` (`src/limits.ts`). Sizes are
checked before the result is allocated.

| Constant | Value | Bounds |
|---|---|---|
| `MAX_VALUE_DEPTH` | 1,000 | lists and dicts nested in one another |
| `MAX_TEXT_LENGTH` | 1,000,000 | UTF-16 code units in a string built by `+`, `*`, `replace`, `join`, `format`, `%` or a case change, and text made from a list or dict (`str`, `repr`, `print`) |
| `MAX_LIST_LENGTH` | 1,000,000 | items in a list made or grown by `+`, `*`, `range`, `split`, `append`, `insert`, `extend` or a comprehension |
| `MAX_LOCAL_SLOTS` | 65,536 | local variable slots |
| `MAX_COMPARE_STEPS` | 10,000,000 | work in one `==`, `!=`, `in`, `index`, `remove`, `sorted`, `min` or `max` (a step is one pair of values, or 100 characters) |

A walk that turns a value into text also costs at least one unit of
`MAX_TEXT_LENGTH` for each list it visits, even one that prints nothing, and
one operation over many values (`join`, `print`, `min`, `dict`) shares one
allowance. A string the program already holds (a constant, or one the embedder
injected) is passed through whatever its length.

Substring search (`in`, `find`, `count`, `split`, `replace`) takes time linear
in the two strings (`src/search.ts`).

## Known limitation

A `def` compiled by `starlark-ast-to-bytecode-compiler` does not run: the
compiler pushes the parameter names and the body in the opposite order to the
one `MAKE_FUNCTION` pops, so the definition raises a `VMError`. `lambda` passes
no names and runs; its body has no `RETURN`, so the value it leaves on the stack
is the result.

## Dependencies

- `@coding-adventures/virtual-machine` -- The GenericVM framework
- Tests only: `@coding-adventures/test-bootstrap` and `@coding-adventures/pbt`

## Development

```bash
npm ci
npm test
```
