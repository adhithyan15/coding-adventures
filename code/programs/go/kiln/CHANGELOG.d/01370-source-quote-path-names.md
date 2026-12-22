# internal/source quotes the path names in its errors

Issue #22446. The linux/amd64 inventory walk and `FreezeRegular` wrote
file names into their error text raw. A name in the source tree may hold
any byte but `/` and NUL, and `key.ValidatePath` lets control characters
through. A file named with a newline or ESC could therefore break a log
line or send escape sequences to a terminal.

- **Fixed.** Ten builders now write the name through a new
  `pathText`, which is `strconv.Quote(short(name))`:
  - from the walk: `wrapOpenRootComponent`, `wrapInventory`,
    `wrapOpenDirectory` and `errDirectoryChanged`;
  - from `Open`: `errNotInventoryFile`;
  - from `FreezeRegular`: `wrapOpenInputAncestor`, `wrapOpenInput`,
    `errInputChanged`, `errInputExceeds` and `errInputChangedReading`.

  That is the form `errNotPortable` and `errReservedName` already used.
  Control characters are dropped, the name is cut to 40 runes, and
  quotes mark where it starts and ends.
- **The walk's own directory reads.** The walk read each directory
  through an `*os.File` named with the raw path. A `Readdirnames` or `Close`
  error (for example, a directory removed mid-walk) therefore carried that
  name, newline and ESC included, in its `*fs.PathError`. The file now has
  the fixed name "inventory directory", and both errors are wrapped with
  `wrapInventory(prefix, err)`. Found by this change's security review.
- **Five more path builders.** `errNotRegularFile`, `errNotTracked`,
  `errUnmerged`, `errUnsupportedMode` and `errNotRegularNoLink` were already
  given `short(path)`, but without quotes. A bidi override such as U+202E
  passed through raw, and nothing marked where the name ended. They now
  take the raw path and use `pathText`.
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
  - The new `TestInventoryWalkQuotesItsDirectoryErrors` runs the walk on a
    removed directory with a hostile name. It checks the quoted prefix and
    that the error still wraps ENOENT.
  - A name holding U+202E and the raw byte 0x9b comes out as the escape
    `\u202e` and U+FFFD.
  - Negative controls: with `pathText` returning the raw name, the hostile
    name test fails with the newline in the text. With the walk's file named
    by `prefix` again and the error unwrapped, the walk test fails on
    `readdirent gone\n\x1b[31m: ...`.
