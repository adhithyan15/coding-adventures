# BVMS-63d: Bounded simulator event consumer for the Board VM CLI

**Status:** Restoration of the existing BVMS-63d contract from issue #20933/current `803a`; this shard is a specification, not a new allocation or qualification result.
**Scope:** Rust `board-vm-cli` simulator consumer (`SimTransport`) and its source-only regression oracle.
**Dependency:** The loopback observer retains at most 128 events (`FAKE_HAL_EVENT_CAPACITY`); the consumer must drain and clear that observer after every raw-frame exchange.

## Contract

`SimTransport` observes the fake HAL after every exchange, renders the retained
prefix, and clears the observer. At most 24 retained events are rendered as
detail lines. If more retained events exist, exactly one combined summary line
reports the hidden retained count and, when applicable, the newly observed HAL
loss count. The display categories are distinct:

- `N retained events hidden` means events were retained but not displayed due
  to the 24-line display bound.
- `N HAL events dropped` means the observer's cumulative dropped counter
  advanced by a known amount.
- `HAL event loss unknown (counter saturated or inconsistent)` means no precise
  delta is safe. Unknown loss is not a zero count and must not be combined with
  a false precise value.

The consumer processes every retained event before deciding whether a known
dropped tail makes the token map untrustworthy. The map contains at most eight
token-to-pin associations. For an uncertain snapshot, clear the map before
processing and again afterward. For a trustworthy snapshot with a known
dropped tail, process the retained prefix with the map that was valid when the
snapshot was observed, then clear the map afterward. Subsequent writes/closes
therefore use `token#N` until a trustworthy open re-establishes an association.
Observer cleanup is independent of whether response encoding succeeds: a
protocol output-buffer error still drains and clears events, and a logging I/O
error is ignored without replaying the same events on the next exchange.

## Drop-counter state machine

The cumulative counter is precise only when snapshots are coherent. With no
prior snapshot, the trusted baseline is effectively zero, so an initial
coherent count is the observed cumulative delta. A counter decrease, an
overflow flag that disagrees with whether the count is nonzero, or `u64::MAX`
makes the snapshot uncertain. Saturation is never reported as a false zero.
After an inconsistent snapshot, the first coherent snapshot is a rebaseline
and remains uncertain; only the following coherent snapshot may report a
precise delta. The baseline must not be trusted again merely because the
observer was cleared.

## Finite public-path oracles

The regression source uses the real
`BoardVmClient<SimTransport<Vec<u8>>, 512, 768, 768>`, the actual host
`upload_blink` helper, and real HELLO/CAPS/upload/RUN/STOP wire methods. The
expected transcripts are literal and finite:

1. Forty RUNs with budget 14, each followed by STOP, produce forty copies of
   the six detail lines
   `D13 open Output`, `D13 HIGH`, `sleep 250 ms`, `D13 LOW`, `sleep 250 ms`,
   `D13 close`: 240 detail lines, zero drops, and no summary.
2. RUN budget 90 produces 33 retained events: the first 24 details, one
   combined `9 retained events hidden` summary, and no loss summary; STOP
   reports one `D13 close`.
3. RUN budget 355 produces 129 events: 128 retained, 24 detail lines, and one
   combined summary containing `104 retained events hidden; 1 HAL events
   dropped`. Its following STOP closes once as `token#1 close`. The next RUN
   budget 14 plus STOP is exactly six lines again, with `D13 close` and no new
   loss.
4. A direct STOP built with `HostSession::with_next_request_id(0x7e31)` must
   encode request ID `0x7e31`, response-required flags, message type STOP, and
   an empty payload. Sending it with a zero-length response buffer returns the
   transport I/O error but still reports exactly one close. The next successful
   STOP reports program ID 1, stopped status, zero open handles, and does not
   replay the close.

Pure counter controls cover `MAX -> MAX`, contradiction/decrease, and coherent
rebaseline sequences, including the rule that the first coherent snapshot
after an inconsistent or saturated interval is uncertain.

## Non-goals and limitations

This shard specifies a behavior contract and finite source tests only. It does
not claim a full hardware qualification, serial/TCP/Bluetooth transport result, WASM
browser result, runtime/coverage result, or generated-warrant result. It does
not establish behavior for an arbitrary observer implementation, arbitrary
logging sink, or unbounded protocol trace. The finite source oracle must remain
independent of generated warrant evidence and must not be presented as proof
that hardware, WASM, or generated artifacts are qualified.

This is the restoration of an already accepted BVMS-63d contract, not a new
backlog item or mutable status table. The spec must be committed before any
implementation commit that claims to restore the contract.
