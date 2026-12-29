# @coding-adventures/ca-capability-analyzer

Static capability analyzer and VER15 CWE detector for TypeScript and JavaScript packages (Spec 13 Layer 3 & 4, VER08 / VER15). Uses only the `typescript` compiler API; zero other third-party runtime dependencies.

## Overview

Every package in this monorepo declares its operating system capability requirements in a `required_capabilities.json` manifest. Pure computation packages declare an empty list (`capabilities: []`), enforcing a deny-by-default execution environment.

`ca-capability-analyzer` statically inspects TypeScript and JavaScript source code to:
1. Detect ambient OS capabilities:
   - `fs:read`: filesystem reads (`readFile`, `readdir`, `stat`, `open`, etc.)
   - `fs:write`: filesystem writes (`writeFile`, `appendFile`, `mkdir`, `unlink`, etc.)
   - `net:socket`: network connections and HTTP (`fetch`, `WebSocket`, `net.connect`, etc.)
   - `process:spawn`: process creation (`spawn`, `exec`, `execFile`, `fork`)
   - `env:read`: environment access (`process.env`, `Deno.env`, `Bun.env`)
   - `ffi:unsafe`: foreign function calls (`process.dlopen`, `ffi-napi`, `bun:ffi`)
   - `time:clock`: system clock checks (`Date.now`, `new Date()`, `performance.now`)
   - `random:entropy`: entropy generation (`Math.random`, `crypto.getRandomValues`)
2. Detect VER15 Common Weakness Enumeration (CWE) patterns:
   - **CWE-1321**: Prototype pollution (`__proto__`, `constructor`, `prototype`, dynamic bracket writes on plain objects)
   - **CWE-1333**: Inefficient regular expressions / ReDoS (catastrophic backtracking shapes, dynamic unvalidated RegExp)
   - **CWE-674**: Uncontrolled recursion (recursive calls lacking depth limits or step budgets)
   - **CWE-94 / CWE-78**: Code and OS command injection (`eval`, `new Function`, dynamic `child_process.exec`)
3. Cross-reference detected capabilities against `required_capabilities.json` in `--strict` mode.

## Manifest loading fails closed

One entry outside the closed Spec 13 taxonomy rejects the whole manifest: an
unknown category or action, an invalid pair such as `audio:read`, a device or
`web-storage:` target outside its grammar, or an unrecognised string. Legacy
string shorthands (`fs:read`, `net:socket`, `process:spawn`, `ffi:unsafe`,
`time:clock`, `random:entropy`) and `category:action[:target]` strings are
still accepted. A `web-storage:` declaration never covers a file access.

## CLI Usage

```bash
# Analyze a package directory
npx ca-capability-analyzer --dir code/packages/typescript/note-frequency

# Strict mode: fail with exit code 1 on any undeclared capability or unexempt CWE
npx ca-capability-analyzer --dir code/packages/typescript/note-frequency --strict

# Machine-readable JSON output
npx ca-capability-analyzer --dir code/packages/typescript/note-frequency --json
```

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Pass: all detected capabilities are declared, no unexempt CWEs |
| `1` | Violations found: undeclared capability or unexempt CWE in `--strict` mode |
| `2` | Error: invalid arguments, file read failure, or malformed JSON |

## Device findings (report-only)

The analyzer also looks for code that reaches a device or browser storage (Spec
13, "Device categories"). Until slice S5 these findings are printed as
`NOT PASSED` and the exit status is unchanged; `--device-mode enforce` makes
them fail.

```text
navigator.clipboard.writeText(t)     clipboard:write
window["navigator"]?.serial          serial:read, serial:write
localStorage.getItem("k")            fs:read:web-storage
navigator[name], const n = navigator UNRESOLVED
let ctx: AudioContextLike            nothing (a type is not a use)
```

Choices where the specification is silent:

- A `navigator` member is followed on any receiver (`deps.navigator`), and so
  are `AudioContext`, `speechSynthesis` and the storage names: an injected host
  still reaches the device.
- `.play()` is flagged only when the receiver looks like a media element (its
  declared type, how it was made, a name starting `audio`, `video`, `media`,
  or a `querySelector` / `getElementById` lookup).
- Only a parameter whose declared type is clearly not the browser's (a
  primitive, array, or a type this file defines as one) hides `window` or
  `navigator`. Untyped, `any`, aliases of `Window` and imported types do not.
- A local `export { navigator as nav }` is UNRESOLVED; `eval`, `Function(..)`,
  timers given text and files that cannot be inspected are too.
- In a file that loads `child_process`, a spawn-named call that cannot be
  attributed to it, or options that might turn on a shell, are UNRESOLVED.
- A `child_process` call proves its arguments only when they are written out as
  literals (an inline callback and `execFile`'s fourth argument aside). A name,
  spread, computed key, `__proto__` or `shell` other than `false` is UNRESOLVED.
- So are computed members of `child_process`, any value use of `Function`,
  `.constructor(text)`, and a timer whose first argument is not provably a
  function (a type annotation is not proof).
- `--json` adds `passed` (false with any device finding) and `enforcedPassed`.
- `if (navigator.clipboard)` and `typeof window` are probes, not access.
- A declared `web-storage:<name>` covers storage findings with the same action,
  whatever the store, because the analyzer cannot tell which store is used.

Not seen: a computed `document.createElement(tag)`, `document` passed on as a
value, runners other than `child_process` (`Bun.spawn`, `Deno.Command`, `execa`)
unless the method is named like its functions and given a literal program.
