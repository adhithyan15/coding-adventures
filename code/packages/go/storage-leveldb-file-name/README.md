# Storage LevelDB File Name

This dependency-free package parses and formats the basename vocabulary owned
by LevelDB 1.23. It does not inspect directories or read the contents of
`CURRENT`.

```go
file, err := storageleveldbfilename.Parse("000042.sst")
name, err := storageleveldbfilename.Format(file)
```

Parsing accepts upstream-compatible zero values and leading zeroes in numeric
names. Formatting is canonical and uses at least six ASCII decimal digits for
numbered files. The parsed `Variant` retains `.sst` and `LOG.old` spellings.
The caller supplies only a basename and performs path joining separately.
