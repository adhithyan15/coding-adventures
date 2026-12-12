# Storage LevelDB Version Apply

This package applies one prepared file patch to an immutable file version. It
removes only exact active `(level, number)` pairs, permits a cross-level move
only when size and both internal-key boundaries match the deleted file, and
rebuilds only affected levels. Refusals return the original version without
publishing any partial state.

```go
next, err := storageleveldbversionapply.Apply(current, patch)
if err != nil {
    return err
}
// Qualify scalar metadata and durability before publishing next.
```

This is an in-memory projection. It does not update manifest scalars, allocate
file numbers, publish durability, or manage retired file lifetime.
