## 0.1.0: hostile suite (MH1)

- Fixed: `replace` joined neighbouring literal parts by copying them, with no
  limit, before looking for any match. A 64 MiB template of literals under a
  1 MiB output budget allocated another 96 MiB (CWE-770). Now at most
  `max_output_bytes` are copied, and the output grows with `try_reserve`.
- Added SafeX-smith (a seeded generator with swarm testing and mutation),
  metamorphic properties with negative controls, a hostile catalogue that
  measures peak memory on a 64 KiB stack, and a heavy example run by hand.
