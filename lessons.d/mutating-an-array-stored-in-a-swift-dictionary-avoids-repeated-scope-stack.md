---
category: Swift
---

# Mutating an Array stored in a Swift dictionary avoids repeated scope-stack copies

When an indexed HTML parser stored each open element depth in a dictionary of
arrays, closing a deep run of same-tag elements did this on every pop:

```swift
if var depths = positions[tag] {
  _ = depths.popLast()
  positions[tag] = depths
}
```

Reading the array into `depths` keeps another reference to its copy-on-write
buffer. Mutating the local can therefore copy the remaining array, and writing
it back repeats that work on the next pop. A pinned optimized run on a 64,000
same-tag close took about 0.55 seconds of user CPU with this shape and about
0.10 seconds after changing it.

Mutate the value through the dictionary subscript's modify accessor so the
stored array is uniquely mutated, then remove its key once the stack becomes
empty:

```swift
positions[tag]?.removeLast()
if positions[tag]?.isEmpty == true {
  positions.removeValue(forKey: tag)
}
```

When a close operation repeatedly removes entries from a dictionary-stored
Swift array, avoid extracting a local copy before mutation. Check the
same-tag deep-close path, since mixed tags can hide this cost.
