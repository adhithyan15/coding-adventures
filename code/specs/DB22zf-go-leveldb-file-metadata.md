# DB22zf Expose scalar metadata for LevelDB version indexing

Add an allocation-free scalar observation to the existing checked
Go file-range value. A level list and file-version index need to
read file identity fields during assembly. The full entry accessor
also provides detached internal-key boundaries for callers that
use them.

```go
type Metadata struct {
    Level    uint32
    Number   uint64
    FileSize uint64
}
func (f File) Metadata() (Metadata, bool)
```

Return the exact admitted values and true for a configured File,
including zero numbers and file sizes. Return zero values and
false for an unconfigured File. The observation owns no slice,
requires no allocation and leaves every key or file state
unchanged. Keep the full Entry ownership and refusal contract.

Use the scalar view in the checked level-list and file-version
constructors for the identity checks. Preserve input order,
existing sentinel identity, ordered lists and the exact index
entries. Keep the key-boundary comparator unchanged. Runtime
dependency edges and package recipes remain stable.

Verify zero and configured metadata, fixed-width boundaries,
allocation-free scalar calls, concurrent entry and metadata
observations and the existing LevelDB reference traces for all
three packages. Run both build recipes for the affected modules,
guided inputs, race, actual i386, Windows compilation and exact
reverse builds.

[Checked file range](DB22zb-go-leveldb-file-range.md)
[Level list](DB22zc-go-leveldb-level-files.md)
[File version](DB22ze-go-leveldb-file-version.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
