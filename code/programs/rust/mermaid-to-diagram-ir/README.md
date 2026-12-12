# mermaid-to-diagram-ir

Command line front end for [`mermaid-diagram-ir-json`](../../../packages/rust/mermaid-diagram-ir-json)
(MD04). It is the **only** component of the bridge with host I/O: it reads
Mermaid source from stdin or one named file (never more than the input bound
plus one byte) and writes one JSON envelope to stdout.

```text
mermaid-to-diagram-ir [--pretty] [FILE]      FILE omitted or "-": stdin

printf 'flowchart LR\nA[Start] --> B{Done?}\n' | mermaid-to-diagram-ir
```

| Exit | Meaning |
|------|---------|
| 0 | `status: "ok"` |
| 1 | `status: "error"` (envelope on stdout) |
| 2 | `status: "unsupported"` family (envelope on stdout) |
| 64 | usage error (stderr only) |
| 74 | unreadable input or not UTF-8 (stderr only) |

Forme's build-time diagram provider is expected to invoke a prebuilt binary (or
`cargo run --release`) with exactly "spawn this executable, write source to its
stdin"; see MD04. The host services are injected through a `Host` trait, so the
whole CLI is tested in memory.
