## Summary

REPO01 1b validation campaign for the paint chain:
- `pixel-container`
- `paint-instructions`
- `paint-vm`
- `paint-vm-svg`

Each package gets property and fuzz suites, seeded and reproducible. Where the output is XML, a strict XML 1.0 parser written for the purpose judges it; that parser has 14 negative controls of its own. Everything the suites found is fixed here.

**paint-vm**
- Deep or self-containing scenes overflowed the stack. They are now refused with `NestingTooDeepError`, at `MAX_NESTING_DEPTH` = 256.
- Total work is bounded too: scenes that share children (2^k leaves from k levels) are refused after `MAX_DISPATCHES` = 2^20 with `SceneTooLargeError`. `deepEqual` has its own budget.

**paint-vm-svg**
- Characters XML cannot carry are refused, naming the field and the code point.
- Forbidden glyph references are no longer written.
- Tab, newline and carriage return now round-trip exactly.
- Path data is checked for finite numbers.
- Layer and clip ids that go into `url(#...)` must be plain names. This closes an injection of an extra external filter and a collision with generated ids, both of which predate this branch.

**pixel-container**
- Fractional and `NaN` coordinates no longer read across two pixels.
- Dimensions are checked: `MAX_PIXELS` caps the allocation and `MAX_SIDE` caps each side.

**paint-instructions**
- Options can no longer override a builder's `kind` or positional fields.

The four changelogs are sharded first, in a byte-exact commit of their own.

## Evidence

- All 1,181 committed book figures render byte-identically (`check:figures`, with a one-byte negative control).
- Tests and coverage:

  | package | tests | lines | branches |
  |---|---|---|---|
  | paint-vm-svg | 118 | 100% | 99.05% (was 90.76%) |
  | paint-vm | 59 | 100% | 99.03% |
  | pixel-container | 32 | 100% | 100% |
  | paint-instructions | 69 | 100% | 100% |

- Every library dependent of pixel-container passes its own suite.
- The canvas and ASCII backends pass against the changed VM.
- Security review: round 1 passed with three LOW findings, all fixed with negative controls.

Stacked on the REPO01 1a PR; deliver after it merges.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
