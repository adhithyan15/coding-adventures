---
category: Compiler / VM / language pipeline
---

# A budget that counts instructions does not bound time: check it after every call that can wait

**What happened.** The Board VM runtime stopped comparing its instruction
budget before every instruction and checked it only where a program can go
backwards: after a taken backward jump. The proof was about instructions (a
slice executes at most `b - 1 + L` of them) and it was right. The device then
gave every background slice a budget of 1, meaning "one lap", so that it would
return to its transport as often as possible.

A security review asked what a slice is when there is no lap. `PUSH_U16
65535` followed by `DUP; CALL time.sleep_ms`, repeated, never jumps back: it
is one slice, at most `L` instructions, exactly as proved. It also sleeps 65.5
seconds every three bytes, about 49 hours in an 8 KB program, and the device
polls its background work synchronously, so for those 49 hours it would not
have answered `STOP`, `RESET_VM` or `PING`. The old per-instruction check had
bounded this by accident (thirteen instructions is at most a few sleeps).

The instruction count was the wrong unit for the promise being made. The
promise was "the host gets the board back", which is about time, and in an
interpreter time is spent in two places: dispatch, which instructions count,
and calls into the host, which they do not.

**The fix.** A third check point: when a capability call that may have waited
returns, the slice ends if its budget is spent. It is on the call path, not
the per-instruction path. The runtime lists the five capabilities that only
touch a register and treats every other id, defined or not, as one that may
wait, so a capability added later is bounded until someone shows it never
waits. The stated bound gained a second line: at most one waiting call after
the budget is reached.

**Do differently.**

- When a budget exists so that something else gets a turn, write the promise
  in the unit the other party experiences (time away), then check that every
  way of spending that unit passes a check point, not only the way the
  counter counts.
- When removing a check that ran everywhere, list what it bounded by
  accident, not only what it was for.
- Classify by allow-list in the safe direction: name the calls that cannot
  wait and let the default be "is a check point".
- A single call can still be long. Say so in the bound instead of implying
  the budget covers it.
- Every crate that restated where blink stops (device, loopback, two
  firmware crates, the TCP server's model, three qualification test files)
  had to be re-derived. The ones computed from a model of the rule needed
  one line added to the model; the ones typed in by hand needed finding.
  `cargo test -p` per package does not reach `code/fixtures`; run the
  fixture's own check script too.
