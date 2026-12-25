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
- values are turned into text without calling methods found on them.

What this does **not** cover:

- It is not a resource sandbox. A program can still use unbounded time and
  memory (large `range()`, string repetition, loops). Only walking a value is
  bounded: nesting over `MAX_VALUE_DEPTH` (1,000) and built text over
  `MAX_TEXT_LENGTH` (1,000,000 characters) raise a `VMError`.
- A plain object injected by the embedder is a dict to the program: all its own
  entries are visible, and getters on it run. Inject data only.
- Result dicts can have own keys named `__proto__`. Copy them with spread or
  `Object.defineProperty`, not `Object.assign`.
- Returned dicts can carry own keys such as `toString` or `valueOf`. Do not
  call `String()` on them, or join or interpolate them: JavaScript would try to
  call that entry and throw. Use `starlarkRepr()`.
- `@coding-adventures/starlark-interpreter` builds its own VM by default, which
  does not use these handlers and does not have these guarantees.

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
