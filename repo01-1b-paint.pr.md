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
  | paint-vm-svg | 125 | 100% | 99.15% (was 90.76%) |
  | paint-vm | 64 | 100% | 99.15% |
  | pixel-container | 32 | 100% | 100% |
  | paint-instructions | 69 | 100% | 100% |

- Every library dependent of pixel-container passes its own suite.
- The canvas and ASCII backends pass against the changed VM.
- **Security review: three rounds passed at this head.**
  - Rounds 1 and 2 found seven LOW items. They are fixed, each with a negative control.
  - Round 3, on those fixes, passed with nothing above LOW.
- **Breaking changes**, with no callers in the repo:
  - `MAX_DISPATCHES` is renamed `RENDER_BUDGET`;
  - gradient ids must now be plain names;
  - a duplicate definition id in one SVG is refused.

**Known LOW follow-ups from round 3** (not fixed here; for a later PR):
1. The SVG output bound is about 1 GB. Strings under 64 characters cost nothing, and escaping can make one 6x longer. Fix: charge for the output actually written.
2. `assembleSvg` spreads `ctx.elements` into `push`, which overflows the stack past about 120,000 elements. This predates the change. Fix: push in a loop.
3. `vm.charge(Infinity)` and `vm.charge(NaN)` are ignored rather than refused. Fix: refuse any value that is not a finite non-negative number.
4. `patch()` callbacks that call `dispatch` each get a fresh budget. This predates the change, and no caller does it. Fix: give one `patch()` one render budget.

Two INFO notes: getters and Proxies can make a field cost one thing and draw another; and a handler must not call `execute()` with the outer SVG context. The canvas and ASCII backends do not yet charge for size.

Stacked on the REPO01 1a PR; deliver after it merges.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
