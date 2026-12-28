## Unreleased — LANG108: core_prelude ALL and function share one table

`core_prelude::function` and `core_prelude::ALL` are now both read from one
table of names and builders, so a function cannot be answered without being
listed. Unit tests check that each listed name builds its own function, that no
name is listed twice, and that an unknown name is refused.
