# host-tap-out

Typed TAP 14 records for the test-bootstrap harness. No operation accepts a line of text.

Contract: [`host-tap-out.warrant`](host-tap-out.warrant). Design: [VER38](../../VER38-host-capabilities-as-warrant-contracts.md).

**Checked today:** the `v1` part of the file (errors, stand-in operations, pure rules).
**Not checked yet:** the `--|` port declaration, which is proposed syntax (VER38 section 3).
No mirror or adapter exists yet.

## Use

```ts
tap.header("typescript", 7n);
tap.plan(1);
tap.ok(1, "lz77.roundtrip");
```

## Vectors every adapter must pass

| Call | Text |
|---|---|
| `ok(1, "a.b")` | `ok 1 - a.b` |
| `bail(InvalidTestId, "x\nok 1 - y")` | `Bail out! invalid test id x\u000aok 1 - y` |
| `not_ok(2, "a", "panic", "the test panicked")` | `not ok 2 - a`, `  ---`, `  failure_id: "panic"`, `  message: "the test panicked"`, `  ...` |
