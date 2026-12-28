## Unreleased — 2026-12-26 — LANG108: back-end tests lower I/O first

Test only: the back-end compatibility tests run `lower_core_io` before handing the module to a back end, since no back end serves an I/O builtin.

