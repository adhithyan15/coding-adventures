- `check_plan` accepts `Direct` file reads. Every other `Direct` rule is
  still `Unsupported`.
  - A **write** stays `Unsupported` on Windows. The agent is Low
    integrity, and no-write-up refuses its write to an ordinary file
    whatever its list says. Expressing the write would mean lowering the
    file's label, which would open the file to every Low-integrity
    process of the user.

