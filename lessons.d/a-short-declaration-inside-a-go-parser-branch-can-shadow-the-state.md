---
category: Testing & coverage
---

# A short declaration inside a Go parser branch can shadow the state it is meant to update

During HWEB32 parsing, a short declaration inside a nested branch reused the
outer state variable name:

```go
ctx, kind, valid := transition(ctx, event)
```

Because `kind` and `valid` were new in that inner lexical block, `ctx` was
also declared there and shadowed the outer parser context. The transition
result did not update the state used by the next scan iteration, and the
compiler reported the inner `ctx` as unused.

Use a distinct result name and assign the outer state only after checking the
transition:

```go
next, kind, valid := transition(ctx, event)
if !valid {
    return failure
}
ctx = next
```

Compile after edits to nested state-machine branches and include a sequence
that depends on the updated state.
