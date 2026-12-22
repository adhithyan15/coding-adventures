# internal/source quotes the path names in its errors

Issue #22446. The linux/amd64 inventory walk and `FreezeRegular` wrote
file names into their error text raw. A name in the source tree may hold
any byte but `/` and NUL, and `key.ValidatePath` lets control characters
through. A file named with a newline or ESC could therefore break a log
line or send escape sequences to a terminal.

- **Fixed.** These ten builders now write the name through a new
  `pathText`, which is `strconv.Quote(short(name))`:
  - from the walk: `wrapOpenRootComponent`, `wrapInventory`,
    `wrapOpenDirectory` and `errDirectoryChanged`;
  - from `Open`: `errNotInventoryFile`;
  - from `FreezeRegular`: `wrapOpenInputAncestor`, `wrapOpenInput`,
    `errInputChanged`, `errInputExceeds` and `errInputChangedReading`.

  That is the form `errNotPortable` and `errReservedName` already used.
  Control characters are dropped, the name is cut to 40 runes, and
  quotes mark where it starts and ends.
- **Text change.** `open input a/b: ...` now reads `open input "a/b": ...`.
  No caller in the module matches on these words, and the full module
  passes.
- **Wrapping is unchanged.** `errors.Is(err, syscall.ENOENT)` still works
  on the open errors.
- **Tests.**
  - `messages_test.go` compares each builder byte for byte with
    `fmt.Errorf("... %q ...", short(s))`.
  - The new `TestInventoryErrorsQuoteHostileNames` walks a real directory
    whose names hold a newline, ESC and BEL. It reaches five of the
    builders through `FreezeRegular` and `Open`, and checks that no
    control character is left and the cause still wraps.
  - Negative control: with `pathText` returning the raw name, that test
    fails with the newline in the text.
