# HOS04e Sleeper/Wakeup Fixture v1

This is the first public shared `sleeper-wakeup-v1` corpus for
[HOS04e](../../HOS04e-sleeper-wakeup-profile.md). It is new fixture content,
hand-derived from the HOS04a process-table contract and the separately staged
HOS04d v2 virtual deadline queue contract. It does not claim byte compatibility
with unavailable local-only HOS04e work.

## Provenance and digest

Expected effects, component histories, snapshots, and failures are enumerated
from the written component and profile rules. They were not captured from a
language implementation. The corpus is conformance input, not executable
policy, replay output, or a scheduler.

```text
File: cases.json
SHA-256: 339d8e33384b62349e732ad21390fc2e97b99867aac2fa6b9363f047bd903086
Schema: schema.json (JSON Schema Draft 2020-12)
```

The digest covers the exact UTF-8 bytes of `cases.json`, including its final
newline. Recompute it with `sha256sum cases.json` or
`Get-FileHash -Algorithm SHA256 cases.json`.

## Contents

- Four bounded operation histories with 17 requests and a full expected
  composed snapshot, ordered effects, or error after every request.
- Three invalid composite snapshots with internally shaped component data but
  broken timer-to-process association/replay consistency.
- Equal-deadline timers wake by `(deadline, timerId)` and an unrelated blocked
  process stays blocked.
- A full queue rejects the second sleep after a successful detached process
  candidate; expected state and effects prove rollback.
- Same-time advance, forward advance, backward-time rejection, malformed
  numeric and key shapes, unknown PID, and a known non-sleepable process.
- `restoreAfter` marks real one-based prefixes, including pending-sleeper and
  post-wake checkpoints with a nonempty harmless clock-advance suffix. At each prefix an implementation must restore the
  full profile snapshot, execute the remaining suffix, and compare all suffix
  results and the final snapshot to uninterrupted execution.

Every failure step includes the complete unchanged profile snapshot and an
empty effects list. Component queue histories include only successful
schedule/advance operations; profile history includes only successful
profile requests. The schema allows malformed request objects so the negative
cases can assert `E_INVALID_REQUEST` before PID or state lookup.

The external `test-adapters/python/verify_machine.py` adapter reuses these same
four histories to exercise the HOS04e reducer through the published HOS03
Machine. It checks Machine ticks, event projection, opaque profile state,
pending stimuli, and one Machine snapshot restore with a pending timer. Its
two malformed outer Machine inputs and one injected unexpected transition
failure are adapter controls, not additional canonical fixture cases.
