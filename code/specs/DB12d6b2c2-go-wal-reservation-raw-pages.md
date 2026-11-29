# DB12d6b2c2 — Capture the bounded WAL reservation before classification

Share the checked page reads between the legacy scanner and the
opt-in witness scanner. Retain all captured pages in physical order,
including the slots beyond a damaged entry.
[WAL reservation](DB12b3-go-wal-append.md) · [Mixed scan](DB12d6b2b2-go-wal-witness-scan.md) · [Page I/O](DB11b-go-page-io.md)

Extend the Go package `storage-wal-reservation`.

```go
func CapturePages(device blockdevicecontract.Device, layout storagepagelayout.Layout) (storagepageio.Pager, [][]byte, error)
```

Share the current pager open, bound checks and reservation read
sequence with the existing Capture entry point. Check the pager
first, the reservation limit of 1,024 pages second, and the slot
width of 48 through 65,536 bytes third. Read each relative page
exactly once in order. Preserve the first lower error. Refusals
return the zero pager and nil pages. Success returns the valid pager
and its owned captured pages.

Capture calls the shared raw operation and retains the current
legacy classification, output and error precedence. A scan
refusal returns its existing zero pager and zero scan. Both calls
observe one stable device interval and issue reads only.

Check exact raw images and ordering, vacancy, valid pages and a
damaged entry followed by an occupied page. Compare Capture with
its previous result across the same layouts and faults. Inject
every read failure and short block in small layouts and check
bounds and detached output. Run both lists, race, vet, tidy, 386,
guided inputs and clean controls for stopping before the complete
reservation or exposing a partial result on a lower read failure.

## Local verification

Commit `cd645af8b79` matched 546 independent read and width faults
across three block widths and four reservation lengths. The
held-out caller compared exact ordered reads, captured bytes, legacy
classifications and detached output. Both lists reached 100%
statement coverage. Race, vet, tidy, Linux/386 and Windows/amd64
compilation passed. The legacy and raw Go fuzz targets each ran
100,000 inputs. Both legacy and both raw mutation controls passed.
The graph and emitted recipes remained exactly equal.
