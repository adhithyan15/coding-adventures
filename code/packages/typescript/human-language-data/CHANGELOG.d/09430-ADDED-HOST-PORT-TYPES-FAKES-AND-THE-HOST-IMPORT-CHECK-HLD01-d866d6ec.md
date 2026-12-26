### Added — Host port types, fakes and the host import check (HLD01 A0a)

- `src/ports.ts`: types only. Reader spawners, scheduler, clock, temp names,
  filesystem ports split by action, and reporter. No adapter, no native default,
  no behaviour change.
- `tests/support/fakes/`: in-memory and fault fakes for those ports.
- `code/scripts/hld_host_imports.py`, run by the portfolio checks: refuses new
  host access in `src/`, imports of `src/host/`, and unlisted consumers.
  `tests/support/host-violators.json` records today's access and only shrinks.
- `required_capabilities.json` is unchanged and still incomplete (slice A0b).
