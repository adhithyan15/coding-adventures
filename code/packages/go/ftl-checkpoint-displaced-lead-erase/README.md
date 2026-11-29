# FTL displaced checkpoint lead erase

`Erase` calls the read-only displaced-lead qualification once, then issues one
ordinary `Device.EraseBlock` for the qualified predecessor lead. It never
chooses a new target or retries an interrupted erase.

Retain the returned device on every outcome. An `AfterPrefix` cut returns the
quarantined partial image. `AfterMedia` returns the fully erased image with a
false acknowledgement. The `Attempted` field distinguishes that lower call
from a refusal during qualification, including a `BeforeAccept` call on block
zero where the receipt fields are all zero.

```go
next, result, err := ftlcheckpointdisplacedleaderase.Erase(
    device, metadata, ledger, profile, bankA, bankB,
    ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete},
)
device = next // Keep next for every outcome, including a returned error.
_ = result
_ = err
```

The ordinary lower erase still requires at least one stale page and rejects
reserved or live pages. A committed checkpoint lead meets that rule because
its pages were programmed as unowned NAND pages. Resume after an interrupted
erase and the next displaced block belong to later operations.

Run the isolated mutation checks with `python3 tools/check_mutations.py` from
this package directory.
