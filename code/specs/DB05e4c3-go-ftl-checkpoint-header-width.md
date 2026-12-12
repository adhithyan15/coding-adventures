# DB05e4c3 — Locate the bank authority from the first checkpoint fragment

The authority page follows a variable number of checkpoint fragments.
The first fragment always starts at the fixed beginning of the bank.
Use its header to compute a bounded expected width before requesting
the authority page. The later authority reader checks the complete
frame and publication before using the bank.
[Checkpoint frame](DB05e4b5-go-ftl-checkpoint-frame.md) · [Bank capacity](DB05e4c1-go-ftl-checkpoint-bank-capacity.md) · [Physical fragments](DB05e4c2-go-ftl-checkpoint-fragments.md)

Extend Go `ftl-metadata-checkpoint-record`.

```go
func DeclaredLength(prefix []byte) (int64, error)
```

Require at least the 12-byte header. Check magic, version, known
flags and reserved bytes in the same order as `Decode`. Calculate
the declared width from the header, conditional last frame, owner
count and trailing checksum. Refuse widths above `MaxFrameSize`
using `ErrLength`. Return zero on refusal. Inspect only the header
bytes and ignore later bytes in the input. Geometry, checksums and
the latest owner relationships are checked when `Decode` receives
the full selected frame.

Share the header rule with `Decode` while preserving its existing
length-before-framing admission and exact downstream refusal order.
Keep every existing canonical frame byte and named mutation witness.

Enumerate all flag and owner-count bytes with a valid surrounding
header. Compare the declared result with a separate arithmetic
model. Cross the header-width boundary and the first framing
refusals while varying bytes beyond the header. Use the five shared
FTLC vectors to locate the page immediately after their fragment
extent. Run both build lists, race, vet, tidy, 386, guided inputs and
clean controls for omitting the optional frame and allowing a
declared width above the codec bound.
