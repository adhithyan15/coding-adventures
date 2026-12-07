# Storage LevelDB Version File Edit

This package projects one decoded `VersionEdit` into a detached file patch.
Deletion pairs are validated before additions, de-duplicated and sorted by
level then number. Valid file additions keep their input order, including
repeated observations. The patch does not apply file identity changes to a
live version.

```go
patch, err := storageleveldbversionfileedit.Prepare(edit)
if err != nil {
    return err
}
for _, file := range patch.Added() {
    _ = file.Entry()
}
```

Every addition is qualified by the file-range package and owns its boundary
bytes. Accessors return independent slices. Any refusal returns an empty patch.
