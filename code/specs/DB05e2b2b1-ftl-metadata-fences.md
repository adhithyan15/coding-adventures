# DB05e2b2b1 — Compose metadata and retirement block fences

Combine the fixed metadata layout with the allocation-retirement ledger
in a pure block-level observation. The result gives the later device
adapter an explicit list of protected metadata blocks and exclusions
for data operations. [Metadata layout](DB05e2b2a-ftl-metadata-layout.md) · [Allocation ledger](DB05d2a-ftl-allocation-retirement.md)

```go
type Fences struct {
    PagesPerBlock int64
    Metadata      []bool
    DataExcluded  []bool
}

type MetadataBlockExcluded struct {
    Block int64
}

func ObserveFences(layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger) (Fences, error)
```

Create `ftl-metadata-fences` in Go. Obtain the layout block fence first
and then the ledger block fence. Forward their unconfigured errors in
that order. Require matching block width and count or return
`ErrGeometryMismatch`. Walk block ordinals in ascending order. A
reserved metadata block already excluded by the ledger returns the
first `MetadataBlockExcluded`, with `ErrMetadataBlockExcluded` as its
wrapped class. This covers factory-bad, draining and retired metadata
blocks. Each refusal returns a zero `Fences`.

Return the exact metadata mask and the union of that mask with the
ledger exclusions for data. Each returned mask owns its bytes. A
caller can change either mask without changing the other mask, the
layout, the ledger or later observations. The two inputs describe
geometry and allocation status. The next step will pair them with
current device evidence before executing a write or a copy.

Check all metadata and ledger status combinations over bounded block
sets. Include several incompatible reserved blocks to confirm ordinal
precedence, exhausted data regions, geometry disagreements, retained
layouts across further ledger changes, and detached result mutations.
Confirm block and page expansions with independent test logic. Run
both command lists, fixed unit/model/fuzz checks, named mutation
controls, race, vet and architecture checks.

## Go verification

The independent model matched 69,440 decisions. It accepted 5,072
aligned inputs and matched the first conflicting block on 64,368
refusals. It checked detached masks and a maximum-size geometry with
every data block excluded. Native tests covered another 34,720 bounded
cases and 2,048 seeded cases. The runtime SHA-256 is
`f134d3edf098de30f82152c5e203c22c48e6ea6aa9c158508fa71df6c31d5408`.

Both command lists passed with 100% statement coverage, race and vet on
Linux. The history fuzz campaign passed 100,000 inputs. All four mutation
controls failed on their modified implementation and passed on the
exact source. Linux/386 tests passed in QEMU and a Windows/amd64 binary
compiled. Native Windows execution is pending.

The emitted commands passed from a clean path with spaces. The graph
has 5,971 packages and 5,970 Linux recipes. Only this leaf, its two
manifest dependencies, and its own recipe were added.
