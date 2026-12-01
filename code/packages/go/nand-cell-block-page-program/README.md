# NAND Cell Block Page Program (Go)

This package programs one selected DB03c3 word line with a byte payload.
Successful programming returns a new block with every other row and the wear
counter unchanged. The selected line consumes its marker even for `0xff`.

```go
next, err := nandcellblockpageprogram.Program(block, page, payload)
if err != nil {
    return err
}
block = next
```

Invalid block and page refusals return the original block and exact error.
An already consumed line forwards its exact DB03c2 refusal. Erase limits do
not block programming because they apply only to block erase.

Run `BUILD` with Go 1.26.1. `tools/check_mutations.py` runs the named wrong-row,
lost-marker, and wear-on-program controls.
