## Unreleased — returning halts instead of restarting the program

* Every `ret_*`, `ret_void` and empty body lowers to `HLT` (`0x01`) instead of
  `JUN 0x000`. The jump was a self-loop only at ROM address 0, so returning
  from `main` restarted it and repeated its RAM writes (#23041).
* `call` is not lowered, so no `BBL` is needed yet.
* The real 4004 has no HLT: this halts the repository's simulators only.
