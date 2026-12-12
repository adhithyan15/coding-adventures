# Go Slotted Page

`storage-slotted-page` encodes fixed-width page bytes with a stable slot
directory. Tombstones preserve ordinals without consuming payload space; live
records are packed backward from the end of the page. `Encode` and `Decode`
return detached bytes and typed errors for malformed or unrepresentable pages.

Run `sh BUILD` to execute the package tests, coverage, race detector, and vet.
