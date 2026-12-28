## [Unreleased] - Harden the host adapter's open

- CWE-59 / CWE-367: opens set `O_NOFOLLOW | O_NONBLOCK` on the targets listed at the new `host::guard_open_flags`.
- Documented the gaps that remain: intermediate components everywhere, and the final component on other targets.
