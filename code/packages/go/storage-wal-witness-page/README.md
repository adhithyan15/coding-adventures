# WAL witness page

This package stores one commit-witness frame in the fixed-width WAL page
envelope. It preserves the page bounds and error identities of
`storage-wal-page-slot` while decoding the distinct kind-4 witness with
`storage-wal-commit-witness`.

`EncodePage` validates the width before the witness and returns an owned page
containing the frame length, complete frame and zero padding. `DecodePage`
distinguishes all-zero vacancy from malformed contents, validates the frame
before checking padding, and returns a witness only when the whole page is
valid.

```go
page, err := storagewalwitnesspage.EncodePage(112,
    storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11})
```

Both the returned page and all inputs are caller-owned. A valid legacy WAL
transaction frame remains a typed witness-kind refusal; this package does not
change the legacy record codec.
