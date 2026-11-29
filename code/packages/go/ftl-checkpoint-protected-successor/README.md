# FTL protected checkpoint successor

`Publish` prepares a successor from one detached NAND capture, preflights its
alternate bank against that same capture, then programs each checkpoint slot
through the metadata device's guarded NAND entry point. The final authority is
written after every checkpoint fragment. The result preserves the publisher's
attempted and acknowledged prefix together with the last physical program
receipt.

The returned device is the state to retain after every attempted write. In
particular, `AfterMedia` can change NAND while the acknowledgement is lost.
Keep the returned value and reopen it on restart.
A refusal before the first program callback returns the original device and a
zero `Result`. The optional per-slot cut selector controls each planned slot;
pass `nil` for complete programs.

```go
next, result, err := ftlcheckpointprotectedsuccessor.Publish(
    device, metadata, ledger, profile, bankA, bankB,
    nil,
)
// Keep next on every outcome: lower media may have changed before an error.
_ = result.Publication
_ = err
```

The caller serializes device access for the duration of the operation. The
package does not alter the input device value.

Run the isolated lost-acknowledgement mutation controls with
`python3 tools/check_mutations.py` from this package directory. They verify
that the returned device retains a physical effect and that a lost authority
acknowledgement is not reported as successful.
