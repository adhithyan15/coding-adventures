# NAND Cell Block Page Read (Go)

This package projects the ordered word lines of a DB03c3 block into eight
parallel cell strings, then delegates selected-row sensing and byte packing to
DB03c1. A full pass voltage reads every byte like DB01. A lower pass voltage
retains each string's first blocking word-line diagnostic.

```go
result, err := nandcellblockpageread.Read(block, page, passMilliVolts)
if err != nil {
    return err
}
fmt.Printf("byte=%02x\n", result.Byte)
```

`Read` does not alter the block, its one-shot markers, cell charges, or wear.
The selected cell bit and pass-blocked result are both reported by each lower
string observation.

Run `BUILD` with Go 1.26.1. `tools/check_mutations.py` exercises the three named
projection and selected-bit controls.
