# host-report

Line-oriented information and problem output, in place of `console.log` and `console.error`.

Contract: [`host-report.warrant`](host-report.warrant). Design: [VER38](../../VER38-host-capabilities-as-warrant-contracts.md).

**Checked today:** the `v1` part of the file (errors, stand-in operations, pure rules).
**Not checked yet:** the `--|` port declaration, which is proposed syntax (VER38 section 3).
No mirror or adapter exists yet.

## Use

```ts
report.info(`${file}: line 97/100`);        // "gate: src/x.ts: line 97/100"
report.problem("coverage below 95%");       // "gate FAILED: coverage below 95%"
```

## Vectors every adapter must pass (prefix `gate: `)

| Line passed (as a JavaScript string) | Line written |
|---|---|
| `"ok"` | `gate: ok` |
| `"a\nnot ok 1 - x"` | `gate: a\u000anot ok 1 - x` |
| `"a\\nb"` (a real backslash) | `gate: a\\nb` |
| `"\u001b[31mred"` | `gate: \u001b[31mred` |
| `"x\u2028y"` | `gate: x\u2028y` |
| `"##[error]boom"` | `gate: #\u0023[error]boom` |
