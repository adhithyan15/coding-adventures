# Storage LevelDB File Version

This package assembles up to seven immutable per-level file snapshots into a
single live file version. Omitted levels are configured empty lists. Every
live file number is indexed once across the version, while the supplied order
within each level is preserved.

```go
version, err := storageleveldbfileversion.New(levelSnapshots)
if err != nil {
    return err
}
level, hasLevel := version.Level(2)
file, isLive := version.Find(17)
```

The result owns its level array and number lookup and can be shared between
readers. This package validates the snapshot only. Edit application,
allocation policy, and retired-file lifetime belong to later layers.
