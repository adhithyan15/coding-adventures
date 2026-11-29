# DB04c2 — Factory-bad NAND blocks and read outcomes

Model one way NAND media can report a permanently unreadable address.
A fixed factory defect table assigns affected blocks when the medium is
configured. The entire affected block remains unavailable for reading.
This slice teaches how a caller distinguishes an address refusal, a
permanent block fault, and a retryable read attempt.

## Standalone profile

Use `code/packages/go/nand-factory-bad-blocks` and the standard library.
A profile has 1–1,024 blocks and 1–256 pages per block. The factory list
may be nil or empty and otherwise contains strictly increasing, unique
block indices. The constructor copies it. A caller can share profiles
between readers without changing their interpretation.

```go
func New(blocks, pagesPerBlock int, badBlocks []int) (Profile, error)
func (p Profile) CheckRead(block, page int) error
func (p Profile) BadBlocks() []int
```

Construction checks geometry, then list length (at most the number of
blocks), then entries in order. For each entry check its address before
strict ordering. Use `ErrGeometry`, `ErrTooManyBadBlocks`, `ErrBlock`
and `ErrBadBlockOrder`. Invalid construction returns the zero profile.
An unconfigured profile reports `ErrUnconfigured` from `CheckRead`.

`CheckRead` checks block, then page, then defect membership. Use
`ErrPage` for an invalid page and `ErrFactoryBadBlock` for a valid
address in a listed block. A nil error forwards the read. Every profile
read preserves state. `BadBlocks` returns a detached copy in increasing
block order. It returns an empty list for the zero profile.

## Compose with scheduled retries

Use the admitted DB04c1 schedule at `6300335e413` and the DB01 Go
logical NAND at `beec98ff314` in test-only composition. All three
components in the test have identical geometry. The admitted
`schedule.go` SHA-256 is
`1ee6952778913757d29511d61c562e37cbd2ccbc87287df39ce0d598af76c906`.
The admitted `nand_flash.go` SHA-256 is
`2ed2ac4e93d4fa7321ca2477f14305d278ebbbcb0f8252ea24e2a0e70d0785fe`.
The schedule accepts the command ordinal first. An address or ordinal
refusal from the schedule consumes no attempt and stops the command.

For an admitted attempt, check the factory block profile before honoring
the scheduled decision. A listed block returns the permanent fault and
no bytes. A coincident scheduled retry expires with that ordinal.
A healthy block returns the scheduled retry with no bytes or invokes
the actual NAND read and returns its detached result. Check that a
permanent refusal skips the media read on every later attempt. Neither
kind of fault modifies NAND bytes, program markers or erase counts.

The profile describes defects present at initialization. A later wear
model sets a retirement policy and specifies what happens to previously
written values when an in-service block becomes unavailable.

## Manual verification

- Exhaust small block masks and every page address against an independent
  list-membership model. Check geometry, error precedence, detached lists,
  zero-value behavior and maximum geometry. Run a deterministic seeded
  composition workload with real media bytes and an observed read-call
  counter across invalid, permanently unavailable, retryable and successful
  commands.
- Validate a bounded shared `nand-factory-bad-blocks.json` fixture with
  schema `coding-adventures.database-media.nand-factory-bad-blocks.v1`.
  Check exact keys, signed 32-bit address tokens, portable counters, unique
  decoded keys and UTF-8. Match each declaration against a separate model,
  then replay through the real composed calls.
- Run native coverage, race/vet, Linux/386 emulation, Windows/amd64
  compilation, 45,000 fixture inputs and 110,000 generated histories.
  Demonstrate clean controls followed by named witnesses for a lost
  last block, an aliased factory list, wrong refusal precedence and a
  permanent fault falling through to media. Route the fixture after the
  package passes independent review.
