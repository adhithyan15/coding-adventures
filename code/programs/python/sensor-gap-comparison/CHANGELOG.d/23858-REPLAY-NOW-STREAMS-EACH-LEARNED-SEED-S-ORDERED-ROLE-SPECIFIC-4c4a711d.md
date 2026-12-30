Replay now streams each learned seed's ordered role-specific absolute errors into
`math.fsum` and records exact counts without building temporary float tuples.
Empty roles and failed checkpoints retain their existing summary values.
