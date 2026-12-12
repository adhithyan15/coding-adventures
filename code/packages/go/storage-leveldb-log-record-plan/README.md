# storage-leveldb-log-record-plan

This package plans the physical fragments for one logical LevelDB log record.
`New` checks the complete signed output extent in constant time and retains
only a constant-size plan. Each independent cursor yields a physical fragment
instruction with its absolute byte location, logical payload range, and any
zero padding that precedes it.

```go
plan, err := storageleveldblogrecordplan.New(appendOffset, int64(len(record)))
if err != nil {
    return err
}
for cursor := plan.Cursor(); ; {
    instruction, ok := cursor.Next()
    if !ok {
        break
    }
    use(instruction)
}
end := plan.End()
```

An empty logical record produces one empty FULL fragment. A zero-value plan
produces no fragment. Nonterminal fragments fill their block, while one to six
unused bytes are skipped as explicit zero padding before the next header. This
package does not write bytes, sequence records, or reassemble fragments.

Run `sh BUILD` for native coverage, race, and vet checks. Run
`sh BUILD_windows` for the same Windows build-plan command list.
