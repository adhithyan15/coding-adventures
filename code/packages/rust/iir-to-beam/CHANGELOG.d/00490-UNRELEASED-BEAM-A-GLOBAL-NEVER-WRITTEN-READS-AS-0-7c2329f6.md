## Unreleased — BEAM: a global never written reads as 0

`global_load` of a global that was never written answered the atom `undefined`; every other column answers 0. It now answers 0 too.

